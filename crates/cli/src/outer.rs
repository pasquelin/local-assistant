//! The actions of an open application, for another assistant of this computer (MCP).
//! The other assistant starts `local-assistant mcp connect NAME`, which reaches the application here.
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

use anyhow::bail;
use local_assistant_core::{
    Assistant, Stop,
    outer::{READ, SEARCH, cards},
    values::Values,
};
use rmcp::{
    ErrorData, RoleClient, RoleServer, ServerHandler, ServiceExt,
    model::{
        CallToolRequest, CallToolRequestParams, CallToolResponse, CallToolResult,
        ClientCapabilities, ClientConfig, ContentBlock, Implementation, ListToolsResult,
        PaginatedRequestParams, ProgressNotificationParam, ServerCapabilities, ServerConfig,
        ServerResult, Tool, ToolAnnotations,
    },
    service::{PeerRequestOptions, RequestContext, RunningService},
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    time::{interval, timeout},
};

use crate::{
    acp::{Connection, Remote, lock},
    config::{Config, read_json},
    kept,
};

/// The program that connects gives its token at once.
const TOKEN_TIME: Duration = Duration::from_secs(5);
/// Tells the other assistant that the person still reads the card.
const WAITING: Duration = Duration::from_secs(5);
const WATCH: Duration = Duration::from_millis(50);

/// How to reach an open application. Only the user of this session can read the file.
#[derive(Serialize, Deserialize)]
struct Door {
    application: String,
    port: u16,
    token: String,
}

/// What the other assistants use, while the application is open.
#[derive(Default)]
pub struct Served {
    assistant: Arc<Mutex<Option<Assistant>>>,
    door: Mutex<Option<(PathBuf, Door)>>,
}

impl Served {
    /// Gives the actions of a new conversation. The door opens with the first one.
    pub fn set(
        &self,
        config: &Config,
        application: &str,
        assistant: Assistant,
        link: &Connection,
        has_forms: bool,
    ) -> anyhow::Result<()> {
        *lock(&self.assistant) = Some(assistant);
        let mut door = lock(&self.door);
        if door.is_none() {
            let listener = std::net::TcpListener::bind(("127.0.0.1", 0))?;
            listener.set_nonblocking(true)?;
            let own = Door {
                application: String::new(),
                port: listener.local_addr()?.port(),
                token: uuid::Uuid::new_v4().to_string(),
            };
            let outer = Outer {
                assistant: self.assistant.clone(),
                config: config.clone(),
                link: link.clone(),
                has_forms,
                left: Stop::default(),
            };
            tokio::spawn(welcome(
                TcpListener::from_std(listener)?,
                own.token.clone(),
                outer,
            ));
            let file = config.doors.join(format!("{}.json", std::process::id()));
            *door = Some((file, own));
        }
        if let Some((file, own)) = door.as_mut()
            && own.application != application
        {
            own.application = application.to_string();
            kept::write(file, &serde_json::to_vec(own)?)?;
        }
        Ok(())
    }

    pub fn close(&self) {
        if let Some((file, _)) = lock(&self.door).take() {
            let _ = fs::remove_file(file);
        }
    }
}

async fn welcome(listener: TcpListener, token: String, outer: Outer) {
    loop {
        let Ok((link, _)) = listener.accept().await else {
            // Too many files open, for example: the next try can succeed.
            tokio::time::sleep(WATCH).await;
            continue;
        };
        let (token, outer) = (token.clone(), outer.for_a_new_link());
        tokio::spawn(async move {
            let left = outer.left.clone();
            let _ = talk(link, &token, outer).await;
            // A card that waits for this assistant has no use any more.
            left.stop();
        });
    }
}

async fn talk(link: TcpStream, token: &str, outer: Outer) -> anyhow::Result<()> {
    let (input, output) = link.into_split();
    let mut input = BufReader::new(input);
    let mut given = String::new();
    let most = token.len() as u64 + 1;
    timeout(TOKEN_TIME, (&mut input).take(most).read_line(&mut given)).await??;
    if given.trim_end() != token {
        bail!("wrong token");
    }
    outer.serve((input, output)).await?.waiting().await?;
    Ok(())
}

/// One other assistant, connected.
struct Outer {
    assistant: Arc<Mutex<Option<Assistant>>>,
    config: Config,
    link: Connection,
    has_forms: bool,
    left: Stop,
}

impl Outer {
    fn for_a_new_link(&self) -> Self {
        Self {
            assistant: self.assistant.clone(),
            config: self.config.clone(),
            link: self.link.clone(),
            has_forms: self.has_forms,
            left: Stop::default(),
        }
    }
}

fn said(answer: Result<String, String>) -> CallToolResponse {
    CallToolResponse::Complete(match answer {
        Ok(text) => CallToolResult::success(vec![ContentBlock::text(text)]),
        Err(text) => CallToolResult::error(vec![ContentBlock::text(text)]),
    })
}

impl ServerHandler for Outer {
    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let asker = context.peer.peer_info();
        let asker = asker.map_or_else(String::new, |own| own.client_info.name.clone());
        let given = request.arguments.unwrap_or_default();
        let stop = Stop::default();
        let (own, assistant, link) = (stop.clone(), self.assistant.clone(), self.link.clone());
        let (config, has_forms) = (self.config.clone(), self.has_forms);
        let mut work = tokio::task::spawn_blocking(move || {
            let mut assistant = lock(&assistant);
            let Some(assistant) = assistant.as_mut().filter(|_| !own.is_stopped()) else {
                return Err("stopped".into());
            };
            let mut person = Remote::outer(&link, own, has_forms, config.language());
            let mut host = config.log.host(&mut person);
            assistant.outer_call(&request.name, &given, &asker, &mut host)
        });
        loop {
            tokio::select! {
                done = &mut work => {
                    if stop.is_stopped() {
                        Remote::close_card(&self.link);
                    }
                    return Ok(said(done.unwrap_or_else(|error| Err(error.to_string()))));
                }
                () = tokio::time::sleep(WATCH) => {
                    if context.ct.is_cancelled() || self.left.is_stopped() {
                        stop.stop();
                    }
                }
            }
        }
    }
}

type Link = RunningService<RoleClient, ClientConfig>;

/// Started by the other assistant. It stays when the application closes, and finds it again.
struct Bridge {
    application: String,
    doors: PathBuf,
    link: tokio::sync::Mutex<Option<Arc<Link>>>,
}

pub async fn connect(config: &Config, application: String) -> anyhow::Result<()> {
    let bridge = Bridge {
        application,
        doors: config.doors.clone(),
        link: tokio::sync::Mutex::default(),
    };
    let stdio = (tokio::io::stdin(), tokio::io::stdout());
    bridge.serve(stdio).await?.waiting().await?;
    Ok(())
}

/// The doors of this application, the last one opened first.
fn doors(folder: &Path, application: &str) -> Vec<(PathBuf, Door)> {
    let mut all: Vec<_> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let date = entry.metadata().ok()?.modified().ok()?;
            let door = serde_json::from_value::<Door>(read_json(&entry.path()).ok()??).ok()?;
            (door.application == application).then(|| (date, entry.path(), door))
        })
        .collect();
    all.sort_by_key(|(date, ..)| std::cmp::Reverse(*date));
    all.into_iter()
        .map(|(_, file, door)| (file, door))
        .collect()
}

impl Bridge {
    async fn link(&self, asker: Option<Implementation>) -> anyhow::Result<Arc<Link>> {
        let mut link = self.link.lock().await;
        if let Some(own) = link.as_ref().filter(|own| !own.is_transport_closed()) {
            return Ok(own.clone());
        }
        for (file, door) in doors(&self.doors, &self.application) {
            let mut stream = match TcpStream::connect(("127.0.0.1", door.port)).await {
                Ok(stream) => stream,
                Err(error) if error.kind() == io::ErrorKind::ConnectionRefused => {
                    // Left by a program that stopped suddenly.
                    let _ = fs::remove_file(file);
                    continue;
                }
                Err(error) => return Err(error.into()),
            };
            stream
                .write_all(format!("{}\n", door.token).as_bytes())
                .await?;
            let asker = asker.clone().unwrap_or_else(|| Implementation::new("", ""));
            let client = ClientConfig::new(ClientCapabilities::default(), asker);
            // Another program can have this port now: it does not know the token.
            let Ok(Ok(own)) = timeout(TOKEN_TIME, client.serve(stream.into_split())).await else {
                continue;
            };
            let own = Arc::new(own);
            *link = Some(own.clone());
            return Ok(own);
        }
        bail!(
            "{0} is not open, or does not give its actions (setting mcp.serve). Ask the person to \
             open {0}, then try again.",
            self.application
        )
    }

    async fn forward(
        &self,
        request: CallToolRequestParams,
        context: &RequestContext<RoleServer>,
    ) -> anyhow::Result<CallToolResponse> {
        let asker = context.peer.peer_info();
        let link = self.link(asker.map(|own| own.client_info.clone())).await?;
        let is_change = ![SEARCH, READ].contains(&request.name.as_ref());
        let mut asked = link
            .send_cancellable_request(
                CallToolRequest::new(request).into(),
                PeerRequestOptions::no_options(),
            )
            .await?;
        let token = context.meta.get_progress_token();
        let mut ticks = interval(WAITING);
        let mut count = 0.0;
        loop {
            tokio::select! {
                answer = &mut asked.rx => {
                    return match answer {
                        Ok(Ok(ServerResult::CallToolResult(own))) => {
                            Ok(CallToolResponse::Complete(own))
                        }
                        Ok(Err(error)) => Err(error.into()),
                        _ if is_change => bail!(
                            "the application closed; the change may be done: read before you retry"
                        ),
                        _ => bail!("the application closed"),
                    };
                }
                () = context.ct.cancelled() => {
                    asked.cancel(None).await?;
                    bail!("cancelled");
                }
                _ = ticks.tick() => {
                    if let Some(token) = token.clone() {
                        count += 1.0;
                        let own = ProgressNotificationParam::new(token, count);
                        let _ = context.peer.notify_progress(own).await;
                    }
                }
            }
        }
    }
}

impl ServerHandler for Bridge {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build()).with_server_info(
            Implementation::new("local-assistant", env!("CARGO_PKG_VERSION")),
        )
    }

    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        let tools = cards(&self.application).map(|card| {
            let input: Map<String, Value> = match card.input {
                Value::Object(input) => input,
                _ => Values::new(),
            };
            let is_read = [SEARCH, READ].contains(&card.name.as_str());
            Tool::new(card.name, card.about, input)
                .with_annotations(ToolAnnotations::new().read_only(is_read))
        });
        Ok(ListToolsResult::with_all_items(tools.to_vec()))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let answer = self.forward(request, &context).await;
        Ok(answer.unwrap_or_else(|error| said(Err(format!("{error:#}")))))
    }
}
