//! Client of MCP servers: their tools become actions of the assistant.
use std::{
    collections::{BTreeMap, HashMap},
    process::Stdio,
    time::Duration,
};

use anyhow::Context;
use local_assistant_core::{Action, Danger, Language, Operation, values::Values};
use rmcp::{
    RoleClient, ServiceError, ServiceExt,
    model::{CallToolRequestParams, ContentBlock, ResourceContents, Tool},
    service::RunningService,
    transport::{
        StreamableHttpClientTransport, TokioChildProcess,
        streamable_http_client::StreamableHttpClientTransportConfig,
    },
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use tokio::{runtime::Handle, time::timeout};

use crate::log::Log;

const CONNECT_TIME: Duration = Duration::from_secs(20);
const CALL_TIME: Duration = Duration::from_secs(60);

/// A server, in the form that other assistants use.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Server {
    Command {
        command: String,
        #[serde(default)]
        args: Vec<String>,
        #[serde(default)]
        env: HashMap<String, String>,
    },
    Http {
        url: String,
        #[serde(default)]
        headers: HashMap<String, String>,
    },
}

/// Replaces `${NAME}` by the variable of the computer: a secret is never in the file.
fn expanded(text: &str) -> anyhow::Result<String> {
    let (mut done, mut rest) = (String::new(), text);
    while let Some((before, after)) = rest.split_once("${") {
        let (name, after) = after
            .split_once('}')
            .with_context(|| format!("}} is missing in {text}"))?;
        done.push_str(before);
        done.push_str(
            &std::env::var(name).with_context(|| format!("the variable {name} is absent"))?,
        );
        rest = after;
    }
    Ok(done + rest)
}

impl Server {
    /// The same server, with its secrets.
    pub fn expanded(&self) -> anyhow::Result<Self> {
        let all = |values: &HashMap<String, String>| -> anyhow::Result<HashMap<_, _>> {
            values
                .iter()
                .map(|(name, value)| Ok((name.clone(), expanded(value)?)))
                .collect()
        };
        Ok(match self {
            Self::Command { command, args, env } => Self::Command {
                command: command.clone(),
                args: args
                    .iter()
                    .map(|arg| expanded(arg))
                    .collect::<anyhow::Result<_>>()?,
                env: all(env)?,
            },
            Self::Http { url, headers } => Self::Http {
                url: expanded(url)?,
                headers: all(headers)?,
            },
        })
    }

    async fn connect(&self) -> anyhow::Result<RunningService<RoleClient, ()>> {
        Ok(match self {
            Self::Command { command, args, env } => {
                // `npx` is `npx.cmd` there, and the system finds only programs in `.exe`.
                #[cfg(windows)]
                let command = {
                    let places = env.get("PATH").map(Into::into);
                    let places = places.or_else(|| std::env::var_os("PATH"));
                    &which::which_in(command, places, std::env::current_dir()?)?
                };
                let mut own = tokio::process::Command::new(command);
                own.args(args).envs(env);
                let (transport, _) = TokioChildProcess::builder(own)
                    .stderr(Stdio::null())
                    .spawn()?;
                ().serve(transport).await?
            }
            Self::Http { url, headers } => {
                let headers = headers
                    .iter()
                    .map(|(name, value)| anyhow::Ok((name.parse()?, value.parse()?)))
                    .collect::<anyhow::Result<_>>()?;
                let config = StreamableHttpClientTransportConfig::with_uri(url.as_str())
                    .custom_headers(headers);
                ().serve(StreamableHttpClientTransport::from_config(config))
                    .await?
            }
        })
    }
}

/// The servers started, and which one has each action.
pub struct Servers {
    handle: Handle,
    running: HashMap<String, RunningService<RoleClient, ()>>,
    tools: HashMap<String, (String, String)>,
    log: Log,
}

pub struct Connected {
    pub servers: Servers,
    pub actions: Vec<Action>,
    /// Servers that do not answer: they do not block the others.
    pub problems: Vec<String>,
}

impl Connected {
    fn new(log: Log) -> Self {
        Self {
            servers: Servers {
                handle: Handle::current(),
                running: HashMap::new(),
                tools: HashMap::new(),
                log,
            },
            actions: Vec::new(),
            problems: Vec::new(),
        }
    }

    fn add(&mut self, server: &str, tool: &Tool, language: Language) {
        let action = action_of(server, tool, language);
        // The card of one tool must never run another one.
        if self.servers.has(&action.id) {
            let problem = format!("{server}: another tool is already named {}", action.id);
            self.problems.push(problem);
            return;
        }
        let place = (server.to_string(), tool.name.to_string());
        self.servers.tools.insert(action.id.clone(), place);
        self.actions.push(action);
    }
}

pub async fn connect(
    servers: BTreeMap<String, Server>,
    language: Language,
    log: &Log,
) -> Connected {
    let starts = servers.into_iter().map(|(name, server)| {
        tokio::spawn(async move {
            let start = async {
                let service = server.connect().await?;
                let tools = service.list_all_tools().await?;
                anyhow::Ok((service, tools))
            };
            let started = timeout(CONNECT_TIME, start)
                .await
                .context("no answer")
                .flatten();
            (name, started)
        })
    });
    // All start together; the result is read by order of name: with two identical tools, the same one is always kept.
    let starts: Vec<_> = starts.collect();
    let mut connected = Connected::new(log.clone());
    for start in starts {
        match start.await {
            Ok((name, Ok((service, tools)))) => {
                for tool in &tools {
                    connected.add(&name, tool, language);
                }
                connected.servers.running.insert(name, service);
            }
            Ok((name, Err(error))) => {
                connected.servers.stopped(&name, &format!("{error:#}"));
                connected.problems.push(format!("{name}: {error:#}"));
            }
            Err(error) => connected.problems.push(error.to_string()),
        }
    }
    connected
}

fn action_of(server: &str, tool: &Tool, language: Language) -> Action {
    let hints = tool.annotations.as_ref();
    let is_read = hints.is_some_and(|hints| hints.read_only_hint == Some(true));
    // Without a hint, the protocol says that a change can destroy data: a card is always shown.
    let hint = hints.and_then(|hints| hints.destructive_hint);
    let is_danger = !is_read && hint != Some(false);
    let effect = match language {
        Language::En => "This tool can destroy data.",
        Language::Fr => "Cet outil peut détruire des données.",
    };
    let title = tool.title.clone().or_else(|| hints?.title.clone());
    Action {
        id: format!("{server}.{}", tool.name),
        title: title.unwrap_or_else(|| tool.name.to_string()),
        about: tool.description.as_deref().unwrap_or_default().to_string(),
        // Without indication, a tool is treated as a change.
        operation: if is_read {
            Operation::Read
        } else {
            Operation::Write
        },
        input: tool.input_schema.as_ref().clone(),
        danger: is_danger.then(|| Danger {
            effect: effect.into(),
            is_final: hint == Some(true),
        }),
    }
}

impl Servers {
    pub fn has(&self, action: &str) -> bool {
        self.tools.contains_key(action)
    }

    pub fn forget(&mut self, action: &str) {
        self.tools.remove(action);
    }

    /// Calls a tool once. After a cut link, a change is never sent again: it may have succeeded.
    /// `None` for an action that no server gives: something else executes it.
    pub fn run(&self, action: &str, values: &Values) -> Option<Result<String, String>> {
        let (server, tool) = self.tools.get(action)?;
        Some(self.called(server, tool, values))
    }

    fn stopped(&self, server: &str, problem: &str) {
        let details = json!({ "server": server, "isDone": false });
        self.log
            .write("server", details, || json!({ "problem": problem }));
    }

    fn called(&self, server: &str, tool: &str, values: &Values) -> Result<String, String> {
        let service = self.running.get(server).ok_or("the server is stopped")?;
        let request = CallToolRequestParams::new(tool.to_string()).with_arguments(values.clone());
        let answer = self
            .handle
            .block_on(async { timeout(CALL_TIME, service.call_tool(request)).await })
            .map_err(|_| {
                self.stopped(server, "no answer");
                "the server does not answer; a change may be done: read before you retry"
            })?
            .map_err(|error| {
                // The server itself refused the call: it still works.
                if !matches!(error, ServiceError::McpError(_)) {
                    self.stopped(server, &error.to_string());
                }
                error.to_string()
            })?;
        let mut texts: Vec<_> = answer.content.iter().map(text_of).collect();
        let has_text = answer
            .content
            .iter()
            .any(|content| content.as_text().is_some());
        if let Some(data) = answer.structured_content.filter(|_| !has_text) {
            texts.push(data.to_string());
        }
        let text = texts.join("\n");
        if answer.is_error == Some(true) {
            Err(text)
        } else {
            Ok(text)
        }
    }
}

/// The model reads only text. It must know that the rest exists.
fn text_of(content: &ContentBlock) -> String {
    match content {
        ContentBlock::Text(text) => text.text.clone(),
        ContentBlock::Resource(own) => match &own.resource {
            ResourceContents::TextResourceContents { text, .. } => text.clone(),
            ResourceContents::BlobResourceContents { uri, .. } => format!("[file: {uri}]"),
            _ => "[resource]".into(),
        },
        ContentBlock::ResourceLink(link) => format!("[link: {} {}]", link.name, link.uri),
        ContentBlock::Image(_) => "[image]".into(),
        ContentBlock::Audio(_) => "[audio]".into(),
        _ => "[other content]".into(),
    }
}

/// The list of servers in a file: `{"mcpServers": {…}}`. Other fields are kept.
pub fn servers_in(file: &Option<Value>) -> anyhow::Result<BTreeMap<String, Server>> {
    let own = file.as_ref().and_then(|file| file.get("mcpServers"));
    let own = own.cloned().unwrap_or_else(|| Value::Object(Map::new()));
    serde_json::from_value(own).context("the list of MCP servers is wrong")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn reads_the_usual_list_and_its_secrets() {
        let file = json!({ "mcpServers": {
            "books": { "command": "node", "args": ["server.js"] },
            "calendar": { "type": "http", "url": "https://example.test/mcp", "headers": { "A": "Bearer ${PATH}" } }
        } });
        let servers = servers_in(&Some(file)).unwrap();
        assert!(
            matches!(&servers["books"], Server::Command { args, .. } if args == &["server.js"])
        );
        let Server::Http { headers, .. } = servers["calendar"].expanded().unwrap() else {
            panic!("not an address")
        };
        assert_eq!(
            headers["A"],
            format!("Bearer {}", std::env::var("PATH").unwrap())
        );
        assert!(expanded("${LOCAL_ASSISTANT_ABSENT}").is_err() && expanded("${PATH").is_err());
    }

    #[test]
    fn a_tool_without_indication_is_a_change() {
        let tool = |hints: Value| -> Tool {
            let own =
                json!({ "name": "t", "inputSchema": { "type": "object" }, "annotations": hints });
            serde_json::from_value(own).unwrap()
        };
        let action = |hints| action_of("s", &tool(hints), Language::En);
        assert_eq!(action(json!({})).operation, Operation::Write);
        assert_eq!(
            action(json!({ "readOnlyHint": true })).operation,
            Operation::Read
        );
        assert!(action(json!({ "destructiveHint": true })).danger.is_some());
        assert_eq!(
            action(json!({})).danger.map(|danger| danger.is_final),
            Some(false)
        );
        assert!(action(json!({ "destructiveHint": false })).danger.is_none());
        assert_eq!(action(json!({})).id, "s.t");
    }

    #[tokio::test]
    async fn two_tools_never_share_an_identifier() {
        let tool = |name| -> Tool {
            serde_json::from_value(json!({ "name": name, "inputSchema": { "type": "object" } }))
                .unwrap()
        };
        let log = Log::new(std::path::Path::new(""), Default::default());
        let mut connected = Connected::new(log);
        connected.add("a", &tool("b.c"), Language::En);
        connected.add("a.b", &tool("c"), Language::En);
        assert_eq!((connected.actions.len(), connected.problems.len()), (1, 1));
        assert_eq!(connected.servers.tools["a.b.c"], ("a".into(), "b.c".into()));
    }
}
