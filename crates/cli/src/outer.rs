//! The actions of an open application, for another assistant of this computer (MCP).
//! The other assistant starts `local-assistant mcp connect NAME`, which reaches the application here.
use std::{
    fs, io,
    path::{Path, PathBuf},
    pin::Pin,
    sync::{Arc, Mutex},
    task::{self, Poll},
    time::Duration,
};

use anyhow::bail;
use local_assistant_core::{
    Assistant, Stop,
    outer::{READ, SEARCH, cards},
    values::Values,
};
use local_assistant_models::{WATCH, digest};
use rmcp::{
    ErrorData, RoleClient, RoleServer, ServerHandler, ServiceExt,
    model::{
        CallToolRequest, CallToolRequestParams, CallToolResponse, CallToolResult,
        ClientCapabilities, ClientConfig, ContentBlock, Implementation, ListToolsResult,
        PaginatedRequestParams, ProgressNotificationParam, ServerCapabilities, ServerConfig,
        ServerResult, Tool, ToolAnnotations,
    },
    service::{PeerRequestOptions, RequestContext, RunningService, ServiceError},
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use tokio::{
    io::{
        AsyncBufRead, AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWriteExt, BufReader, ReadBuf,
    },
    net::{TcpListener, TcpStream},
    time::{interval, sleep, timeout},
};

use crate::{
    config::{Config, read_json, write_own},
    remote::{Connection, Remote, Turns, lock},
};

/// The program that connects gives its token at once.
const TOKEN_TIME: Duration = Duration::from_secs(5);
/// Tells the other assistant that the person still reads the card.
const WAITING: Duration = Duration::from_secs(5);
/// Longer than a token with the name of an application.
const LINE_LENGTH: u64 = 10_000;

/// How to reach an open application. Only the user of this session can read the file.
#[derive(Serialize, Deserialize)]
struct Door {
    application: String,
    port: u16,
    token: String,
}

/// The interface of the application.
#[derive(Clone)]
pub struct Person {
    pub link: Connection,
    pub cards: Arc<Turns>,
    pub has_forms: bool,
}

/// The actions of one conversation.
#[derive(Clone)]
struct Serving {
    application: String,
    assistant: Arc<Mutex<Assistant>>,
    /// The program now serves an application with another name.
    gone: Stop,
}

/// What the other assistants use, while the application is open.
#[derive(Default)]
pub struct Served {
    serving: Arc<Mutex<Option<Serving>>>,
    door: Mutex<Option<(PathBuf, Door)>>,
}

impl Served {
    /// Gives the actions of a new conversation, without waiting for a call in progress.
    /// The door opens with the first one.
    pub fn set(
        &self,
        config: &Config,
        application: &str,
        assistant: Assistant,
        person: Person,
    ) -> anyhow::Result<()> {
        {
            let mut serving = lock(&self.serving);
            let former = serving.take();
            let gone = match former {
                Some(own) if own.application == application => own.gone,
                former => {
                    former.iter().for_each(|own| own.gone.stop());
                    Stop::default()
                }
            };
            *serving = Some(Serving {
                application: application.to_string(),
                assistant: Arc::new(Mutex::new(assistant)),
                gone,
            });
        }
        let mut door = lock(&self.door);
        if door.is_none() {
            let listener = std::net::TcpListener::bind(("127.0.0.1", 0))?;
            listener.set_nonblocking(true)?;
            let own = Door {
                application: String::new(),
                port: listener.local_addr()?.port(),
                token: uuid::Uuid::new_v4().to_string(),
            };
            tokio::spawn(welcome(
                TcpListener::from_std(listener)?,
                own.token.clone(),
                Inside {
                    serving: self.serving.clone(),
                    config: config.clone(),
                    person,
                },
            ));
            let file = config.doors.join(format!("{}.json", std::process::id()));
            *door = Some((file, own));
        }
        if let Some((file, own)) = door.as_mut()
            && own.application != application
        {
            let new = Door {
                application: application.to_string(),
                token: own.token.clone(),
                ..*own
            };
            write_own(file, &serde_json::to_vec(&new)?)?;
            *own = new;
        }
        Ok(())
    }

    pub fn close(&self) {
        if let Some((file, _)) = lock(&self.door).take() {
            let _ = fs::remove_file(file);
        }
    }
}

/// What each other assistant shares.
#[derive(Clone)]
struct Inside {
    serving: Arc<Mutex<Option<Serving>>>,
    config: Config,
    person: Person,
}

async fn welcome(listener: TcpListener, token: String, inside: Inside) {
    loop {
        let Ok((link, _)) = listener.accept().await else {
            // Too many files open, for example: the next try can succeed.
            sleep(WATCH).await;
            continue;
        };
        let (token, inside) = (token.clone(), inside.clone());
        tokio::spawn(async move {
            let left = Stop::default();
            let _ = talk(link, &token, inside, left.clone()).await;
            // A card that waits for this assistant has no use any more.
            left.stop();
        });
    }
}

async fn line(input: &mut (impl AsyncBufRead + Unpin)) -> anyhow::Result<String> {
    let mut text = String::new();
    let most = input.take(LINE_LENGTH);
    timeout(TOKEN_TIME, { most }.read_line(&mut text)).await??;
    Ok(text.trim_end().to_string())
}

/// Each side proves that it knows the token. The application first: after a sudden stop, another
/// program can have its port.
async fn talk(link: TcpStream, token: &str, inside: Inside, left: Stop) -> anyhow::Result<()> {
    let (input, mut output) = link.into_split();
    let mut input = BufReader::new(input);
    let question = line(&mut input).await?;
    output
        .write_all(format!("{}\n", proof(token, &question)).as_bytes())
        .await?;
    let given = line(&mut input).await?;
    let Some(application) = given
        .strip_prefix(token)
        .and_then(|name| serde_json::from_str::<String>(name).ok())
    else {
        bail!("wrong token");
    };
    let serving = lock(&inside.serving).clone();
    let Some(Serving { gone, .. }) = serving.filter(|own| own.application == application) else {
        bail!("another application is open here");
    };
    let input = Ending {
        input,
        left: left.clone(),
    };
    let outer = Outer {
        inside,
        application,
        left: left.clone(),
    };
    let mut service = outer.serve((input, output)).await?;
    while !left.is_stopped() && !gone.is_stopped() && !service.is_closed() {
        sleep(WATCH).await;
    }
    left.stop();
    service.close().await?;
    Ok(())
}

fn proof(token: &str, question: &str) -> String {
    digest(&format!("{token} {question}"))
}

/// Tells at once that the other side left. The library first waits for the calls in progress.
struct Ending<R> {
    input: R,
    left: Stop,
}

impl<R: AsyncRead + Unpin> AsyncRead for Ending<R> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        context: &mut task::Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let before = buffer.filled().len();
        let done = Pin::new(&mut self.input).poll_read(context, buffer);
        if let Poll::Ready(own) = &done
            && (own.is_err() || buffer.filled().len() == before)
        {
            self.left.stop();
        }
        done
    }
}

/// One other assistant, connected.
struct Outer {
    inside: Inside,
    application: String,
    left: Stop,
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
        let serving = lock(&self.inside.serving).clone();
        let Some(serving) = serving.filter(|own| own.application == self.application) else {
            return Ok(said(Err(format!("{} is not open", self.application))));
        };
        let asker = context.peer.peer_info();
        let asker = asker.map_or_else(String::new, |own| own.client_info.name.clone());
        let stop = Stop::default();
        let (own, inside) = (stop.clone(), self.inside.clone());
        let mut work = tokio::task::spawn_blocking(move || {
            let mut assistant = lock(&serving.assistant);
            if own.is_stopped() {
                return Err("stopped".into());
            }
            let Person {
                link,
                cards,
                has_forms,
            } = &inside.person;
            let language = inside.config.language();
            let mut person = Remote::outer(link, cards, own, *has_forms, language);
            let mut host = inside.config.log.host(&mut person);
            let given = request.arguments.unwrap_or_default();
            assistant.outer_call(request.name.into_owned(), given, &asker, &mut host)
        });
        loop {
            tokio::select! {
                done = &mut work => {
                    return Ok(said(done.unwrap_or_else(|error| Err(error.to_string()))));
                }
                () = sleep(WATCH) => {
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
    left: Stop,
}

pub async fn connect(config: &Config, application: String) -> anyhow::Result<()> {
    let bridge = Bridge {
        application,
        doors: config.doors.clone(),
        link: tokio::sync::Mutex::default(),
        left: Stop::default(),
    };
    let input = Ending {
        input: tokio::io::stdin(),
        left: bridge.left.clone(),
    };
    let stdio = (input, tokio::io::stdout());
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
            let question = uuid::Uuid::new_v4().to_string();
            stream.write_all(format!("{question}\n").as_bytes()).await?;
            let mut stream = BufReader::new(stream);
            if line(&mut stream).await.ok() != Some(proof(&door.token, &question)) {
                continue;
            }
            stream
                .write_all(format!("{}{}\n", door.token, json!(self.application)).as_bytes())
                .await?;
            let asker = asker.clone().unwrap_or_else(|| Implementation::new("", ""));
            let client = ClientConfig::new(ClientCapabilities::default(), asker);
            let Ok(Ok(own)) = timeout(TOKEN_TIME, client.serve(tokio::io::split(stream))).await
            else {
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
                        Ok(Err(error @ ServiceError::McpError(_))) => Err(error.into()),
                        _ if is_change => bail!(
                            "the application closed; the change may be done: read before you retry"
                        ),
                        _ => bail!("the application closed"),
                    };
                }
                () = async {
                    while !context.ct.is_cancelled() && !self.left.is_stopped() {
                        sleep(WATCH).await;
                    }
                } => {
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
