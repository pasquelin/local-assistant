//! Serves one application on the standard input and output, with the Agent Client Protocol.
//! The application executes its actions and shows the cards: the engine only asks.
use std::{
    collections::{BTreeMap, HashMap},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use agent_client_protocol::{
    Agent, Error, JsonRpcNotification, JsonRpcRequest, JsonRpcResponse, Stdio,
    v1::{
        Responder,
        schema::{
            AgentCapabilities, CancelNotification, ContentBlock, ContentChunk,
            DeleteSessionRequest, DeleteSessionResponse, Implementation, InitializeRequest,
            InitializeResponse, ListSessionsRequest, ListSessionsResponse, LoadSessionRequest,
            LoadSessionResponse, McpCapabilities, McpServer, NewSessionRequest, NewSessionResponse,
            PromptRequest, PromptResponse, SessionCapabilities, SessionConfigOption,
            SessionConfigOptionValue, SessionConfigSelectOption, SessionDeleteCapabilities,
            SessionId, SessionInfo, SessionListCapabilities, SessionNotification, SessionUpdate,
            SetSessionConfigOptionRequest, SetSessionConfigOptionResponse, StopReason,
        },
    },
};
use local_assistant_core::{
    Application, Assistant, AssistantError, Stop, conversation::Said, settings::ONLINE, shown,
};
use local_assistant_models::{ModelCard, Role, WATCH};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use tokio::runtime::Handle;

use crate::{
    LAST_TASKS,
    config::Config,
    engine::{self, Chosen, Opened},
    kept::{self, Place},
    mcp::{self, Server, Servers},
    online,
    outer::{Person, Served},
    remote::{Connection, Remote, Turns, failure, lock, refused},
};

/// Description of the application, in the `_meta` of `session/new`.
const APPLICATION: &str = "local-assistant/application";
/// Name of the application, in the `_meta` of `session/list`.
const NAME: &str = "local-assistant/name";
const MODEL: &str = "model";
#[derive(Clone, Debug, Serialize, Deserialize, JsonRpcRequest)]
#[request(method = "_local-assistant/models/list", response = ModelsResponse)]
struct ListModels {}

#[derive(Clone, Debug, Serialize, Deserialize, JsonRpcRequest)]
#[request(method = "_local-assistant/models/download", response = ModelsResponse)]
struct DownloadModel {
    id: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonRpcNotification)]
#[notification(method = "_local-assistant/models/stop")]
struct StopDownload {
    id: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonRpcRequest)]
#[request(method = "_local-assistant/models/remove", response = ModelsResponse)]
struct RemoveModel {
    id: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonRpcNotification)]
#[notification(method = "_local-assistant/models/progress")]
struct Progress {
    id: String,
    present: u64,
    bytes: u64,
}

/// The person agreed to send the conversation to this service.
#[derive(Clone, Serialize, Deserialize, JsonRpcRequest)]
#[request(method = "_local-assistant/online/accept", response = OnlineResponse)]
struct AcceptOnline {
    application: String,
    address: String,
    key: Option<String>,
}

/// A request is written in the traces of the library: the key never is.
impl std::fmt::Debug for AcceptOnline {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "AcceptOnline({}, {})",
            self.application, self.address
        )
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonRpcRequest)]
#[request(method = "_local-assistant/online/refuse", response = OnlineResponse)]
struct RefuseOnline {
    application: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonRpcResponse)]
struct OnlineResponse {}

#[derive(Clone, Debug, Serialize, Deserialize, JsonRpcNotification)]
#[notification(method = "_local-assistant/not-kept")]
#[serde(rename_all = "camelCase")]
struct NotKept {
    session_id: SessionId,
    reason: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonRpcResponse)]
struct ModelsResponse {
    models: Vec<ModelState>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ModelState {
    id: String,
    role: Role,
    name: String,
    publisher: String,
    license: String,
    bytes: u64,
    is_present: bool,
    /// The settings use this model.
    is_chosen: bool,
    /// Service that receives the conversation. Absent: the model is on the computer.
    #[serde(skip_serializing_if = "Option::is_none")]
    online: Option<String>,
}

/// The conversation in progress. There is one: the models take most of the memory.
struct Session {
    id: SessionId,
    assistant: Mutex<Assistant>,
    place: Mutex<Place>,
    servers: Servers,
    /// Stop of the request in progress.
    turn: Mutex<Option<Stop>>,
    model: Mutex<String>,
    application: String,
}

struct Service {
    config: Config,
    session: Mutex<Option<Arc<Session>>>,
    /// Models without a conversation, ready for the next one.
    opened: Mutex<Opened>,
    cards: Arc<Turns>,
    served: Served,
    has_forms: AtomicBool,
    downloads: Mutex<HashMap<String, Stop>>,
    /// Name of the last application that opened a conversation.
    application: Mutex<String>,
}

/// One request. The conversation is free again when it ends, even after a failure.
struct Turn {
    session: Arc<Session>,
    stop: Stop,
}

impl Drop for Turn {
    fn drop(&mut self) {
        *lock(&self.session.turn) = None;
    }
}

impl Session {
    /// Reserves the conversation for one request. A stop can arrive as soon as this returns.
    fn begin(self: Arc<Self>) -> Result<Turn, Error> {
        let mut turn = lock(&self.turn);
        if turn.is_some() {
            return Err(refused("a request is already in progress"));
        }
        let stop = turn.insert(Stop::default()).clone();
        drop(turn);
        Ok(Turn {
            session: self,
            stop,
        })
    }

    fn stop(&self) {
        if let Some(stop) = lock(&self.turn).as_ref() {
            stop.stop();
        }
    }
}

impl Service {
    /// The application is closed: nothing must continue.
    async fn close(&self) {
        let session = lock(&self.session).take();
        lock(&self.downloads).values().for_each(Stop::stop);
        if let Some(session) = session {
            session.stop();
            // The request in progress keeps its conversation, and needs the clock that the end of the program stops.
            let end = async {
                while lock(&session.turn).is_some() {
                    tokio::time::sleep(WATCH).await;
                }
            };
            let _ = tokio::time::timeout(LAST_TASKS, end).await;
        }
    }

    fn session(&self, id: &SessionId) -> Result<Arc<Session>, Error> {
        lock(&self.session)
            .clone()
            .filter(|session| session.id == *id)
            .ok_or_else(|| refused("this session is closed"))
    }

    fn models(&self) -> Result<ModelsResponse, Error> {
        let chosen =
            Chosen::new(&self.config.catalog, &self.config.layered.settings).map_err(failure)?;
        let models = self
            .config
            .catalog
            .models()
            .iter()
            .map(|model| ModelState {
                id: model.id.clone(),
                role: model.role,
                name: model.name.clone(),
                publisher: model.publisher.clone(),
                license: model.license.clone(),
                bytes: model.bytes,
                is_present: self.config.store.is_present(model),
                is_chosen: chosen.all().any(|own| own.id == model.id),
                online: None,
            })
            .chain(self.online_state()?)
            .collect();
        Ok(ModelsResponse { models })
    }

    /// The online model, if the application allows it. Present: the person agreed.
    fn online_state(&self) -> Result<Option<ModelState>, Error> {
        if !online::is_allowed(&self.config) {
            return Ok(None);
        }
        let address = online::service(&self.config).map_err(failure)?;
        Ok(Some(ModelState {
            id: ONLINE.into(),
            role: Role::Conversation,
            name: self.config.layered.settings.online.model.clone(),
            publisher: address.clone(),
            license: String::new(),
            bytes: 0,
            is_present: self.is_online_accepted(&lock(&self.application))?,
            is_chosen: online::is_chosen(&self.config),
            online: Some(address),
        }))
    }

    fn is_online_accepted(&self, application: &str) -> Result<bool, Error> {
        online::is_accepted(&self.config, application).map_err(failure)
    }

    /// Without the agreement of the person, the application receives what it must show them.
    fn check_online(&self, application: &str) -> Result<(), Error> {
        online::service(&self.config).map_err(|error| refused(error.to_string()))?;
        if self.is_online_accepted(application)? {
            return Ok(());
        }
        let warning = online::warning(&self.config).map_err(failure)?;
        Err(refused(json!({ "onlineModel": warning })))
    }

    fn accept_online(&self, request: &AcceptOnline) -> Result<OnlineResponse, Error> {
        let AcceptOnline {
            application,
            address,
            key,
        } = request;
        if self.config.page.is_some() {
            return Err(refused("the person accepts in the window of the service"));
        }
        online::accept(&self.config, application, address, key.as_deref())
            .map_err(|error| refused(format!("{error:#}")))?;
        Ok(OnlineResponse {})
    }

    /// The conversation in progress stops too, if it uses the service.
    fn refuse_online(&self, request: &RefuseOnline) -> Result<OnlineResponse, Error> {
        let application = self.config.owner(&request.application);
        let uses = |session: &mut Arc<Session>| {
            session.application == application && *lock(&session.model) == ONLINE
        };
        if let Some(session) = lock(&self.session).take_if(uses) {
            session.stop();
        }
        online::refuse(&self.config, application).map_err(|error| failure(format!("{error:#}")))?;
        Ok(OnlineResponse {})
    }

    /// The conversation models that are ready: the person can change during a session.
    fn options(&self, current: &str) -> Vec<SessionConfigOption> {
        let online = self.online_state().ok().flatten();
        let online = online.filter(|model| model.is_present);
        let models: Vec<_> = engine::present(&self.config)
            .map(|model| (model.id.clone(), model.name.clone()))
            .chain(online.map(|model| (model.id, model.name)))
            .map(|(id, name)| SessionConfigSelectOption::new(id, name))
            .collect();
        vec![SessionConfigOption::select(
            MODEL,
            "Model",
            current.to_string(),
            models,
        )]
    }

    /// The kept conversations of an application. The last one opened, if the message names none.
    fn list(&self, request: &ListSessionsRequest) -> Result<ListSessionsResponse, Error> {
        let meta = request.meta.as_ref();
        let name = meta
            .and_then(|meta| meta.get(NAME))
            .and_then(Value::as_str)
            .map_or_else(
                || lock(&self.application).clone(),
                |name| self.config.owner(name).to_string(),
            );
        let all = kept::list(&self.config).map_err(failure)?;
        let all = all.into_iter().filter_map(|own| {
            let about = own.about.filter(|about| about.application == name)?;
            Some(
                SessionInfo::new(own.id, "/")
                    .title(shown(&about.title))
                    .updated_at(about.changed.to_string()),
            )
        });
        Ok(ListSessionsResponse::new(all.collect()))
    }

    /// The conversation in progress ends too: its next answer would write the file again.
    fn delete(&self, request: &DeleteSessionRequest) -> Result<DeleteSessionResponse, Error> {
        let is_own = |session: &mut Arc<Session>| session.id == request.session_id;
        // Apart: a stop or an answer of the application needs the session while this one waits.
        let session = lock(&self.session).take_if(is_own);
        if let Some(session) = &session {
            session.stop();
            // A request in progress writes the file when it ends.
            let _assistant = lock(&session.assistant);
            lock(&session.place).leave();
        }
        let id = request.session_id.to_string();
        if session.is_none()
            && let Some(page) = &self.config.page
        {
            Place::open(&self.config, &id, page).map_err(|error| refused(format!("{error:#}")))?;
        }
        match kept::delete(&self.config, &id) {
            Err(error) => Err(failure(format!("{error:#}"))),
            // An open conversation can have no file yet.
            Ok(false) if session.is_none() => Err(refused(format!(
                "no conversation has the name {}",
                request.session_id
            ))),
            Ok(_) => Ok(DeleteSessionResponse::new()),
        }
    }

    /// Continues a kept conversation. The application first receives all that was said.
    fn load(
        &self,
        request: LoadSessionRequest,
        link: &Connection,
    ) -> Result<LoadSessionResponse, Error> {
        let id = request.session_id.clone();
        let new = NewSessionRequest::new(request.cwd)
            .mcp_servers(request.mcp_servers)
            .meta(request.meta);
        let (opened, said) = self.open(new, Some(&id.to_string()), link)?;
        for own in said {
            let chunk = |text: String| ContentChunk::new(ContentBlock::from(text));
            let update = match own {
                Said::Person(text) => SessionUpdate::UserMessageChunk(chunk(shown(&text))),
                Said::Assistant(text) => SessionUpdate::AgentMessageChunk(chunk(text)),
            };
            let _ = link.send_notification(SessionNotification::new(id.clone(), update));
        }
        Ok(LoadSessionResponse::new()
            .config_options(opened.config_options)
            .meta(opened.meta))
    }

    fn open(
        &self,
        request: NewSessionRequest,
        former: Option<&str>,
        link: &Connection,
    ) -> Result<(NewSessionResponse, Vec<Said>), Error> {
        let own = request
            .meta
            .as_ref()
            .and_then(|meta| meta.get(APPLICATION))
            .cloned();
        if self.config.page.is_some() && !request.mcp_servers.is_empty() {
            // It would start programs of this computer, or reach its network.
            return Err(refused("a web page cannot give MCP servers"));
        }
        let servers = request
            .mcp_servers
            .into_iter()
            .filter_map(server_of)
            .collect::<BTreeMap<_, _>>();
        let mut application: Application = match own {
            Some(own) => serde_json::from_value(own).map_err(|error| refused(error.to_string()))?,
            None if servers.is_empty() => {
                return Err(refused(format!(
                    "give _meta[\"{APPLICATION}\"] or an MCP server"
                )));
            }
            None => engine::unnamed(),
        };
        let name = self.config.owner(&application.name).to_string();
        lock(&self.application).clone_from(&name);
        let read = || match former {
            Some(id) => Place::open(&self.config, id, &name)
                .map(|(place, conversation)| (place, Some(conversation)))
                .map_err(|error| refused(format!("{error:#}"))),
            None => Ok((Place::new(&name), None)),
        };
        // Refused before the conversation in progress ends.
        read()?;
        let chosen = Chosen::new(&self.config.catalog, &self.config.layered.settings);
        let room = chosen.and_then(|chosen| chosen.missing(&self.config.store));
        room.map_err(|error| refused(format!("{error:#}")))?;
        let mut missing = self.models()?.models;
        missing.retain(|model| model.is_chosen && !model.is_present && model.online.is_none());
        if !missing.is_empty() {
            return Err(refused(json!({ "missingModels": missing })));
        }
        if online::is_chosen(&self.config) {
            self.check_online(&name)?;
        }
        let mut opened = lock(&self.opened);
        // The former conversation ends. Its model stays open, but keeps nothing of it.
        let old = lock(&self.session).take();
        if let Some(old) = old {
            old.stop();
            // Waits for the end of its request.
            let mut assistant = lock(&old.assistant);
            let talk = assistant.release();
            lock(&old.place).leave();
            drop(assistant);
            if *lock(&old.model) == self.config.layered.settings.models.conversation {
                opened.talk = talk;
            }
        }
        // Read now: the request that just ended could have written in this same conversation.
        let (place, conversation) = read()?;
        let runtime = Handle::current();
        let (connected, models) = std::thread::scope(|scope| {
            let connected = scope.spawn(|| {
                runtime.block_on(mcp::connect(
                    servers,
                    self.config.language(),
                    &self.config.log,
                ))
            });
            let models = opened.open(&self.config);
            (connected.join(), models)
        });
        let mut connected = connected.map_err(|_| failure("the MCP servers stopped"))?;
        models.map_err(failure)?;
        // The card describes the action of the application: the same one must run.
        for action in &application.actions {
            connected.servers.forget(&action.id);
        }
        let declared = self
            .config
            .layered
            .settings
            .mcp
            .serve
            .then(|| application.clone());
        application.extend(connected.actions);
        let mut assistant = opened.join(&self.config, application).map_err(|error| {
            // A model that failed must not serve again.
            *opened = Opened::default();
            failure(error)
        })?;
        let said = match conversation {
            Some(conversation) => {
                let said = conversation.said.clone();
                assistant.resume(conversation).map_err(failure)?;
                said
            }
            None => Vec::new(),
        };
        let id = SessionId::new(place.id.clone());
        let model = self.config.layered.settings.models.conversation.clone();
        let options = self.options(&model);
        *lock(&self.session) = Some(Arc::new(Session {
            id: id.clone(),
            assistant: Mutex::new(assistant),
            servers: connected.servers,
            turn: Mutex::default(),
            model: Mutex::new(model),
            application: name.clone(),
            place: Mutex::new(place),
        }));
        if let Some(declared) = declared {
            let done = opened.outer(&self.config, declared).and_then(|assistant| {
                let person = Person {
                    link: link.clone(),
                    cards: self.cards.clone(),
                    has_forms: self.has_forms.load(Ordering::Relaxed),
                };
                self.served.set(&self.config, &name, assistant, person)
            });
            if let Err(error) = done {
                // The conversation works without it.
                self.config.log.failed("serve", &error);
                let text = format!("other assistants cannot use this application: {error:#}");
                connected.problems.push(text);
            }
        }
        let problems: Vec<_> = connected.problems.iter().map(|text| shown(text)).collect();
        let problems = Map::from_iter([("local-assistant/problems".into(), json!(problems))]);
        let opened = NewSessionResponse::new(id)
            .config_options(options)
            .meta(problems);
        Ok((opened, said))
    }

    fn prompt(
        &self,
        request: PromptRequest,
        turn: Turn,
        link: &Connection,
    ) -> Result<PromptResponse, Error> {
        let Turn { session, stop } = &turn;
        let texts: Vec<_> = request
            .prompt
            .iter()
            .filter_map(|block| match block {
                ContentBlock::Text(text) => Some(text.text.as_str()),
                _ => None,
            })
            .collect();
        let mut person = Remote {
            link,
            cards: &self.cards,
            id: session.id.clone(),
            servers: Some(&session.servers),
            stop: stop.clone(),
            has_forms: self.has_forms.load(Ordering::Relaxed),
            language: self.config.language(),
            calls: 0,
        };
        let mut assistant = lock(&session.assistant);
        let log = &self.config.log;
        let answer = log.ask(&mut assistant, &texts.join("\n"), &mut person, stop);
        let kept = lock(&session.place).save(&self.config, assistant.kept());
        drop(assistant);
        if let Err(error) = kept {
            log.failed("notKept", &error);
            let _ = link.send_notification(NotKept {
                session_id: session.id.clone(),
                reason: format!("{error:#}"),
            });
        }
        match answer {
            Ok(_) => Ok(PromptResponse::new(StopReason::EndTurn)),
            Err(AssistantError::Stopped) => Ok(PromptResponse::new(StopReason::Cancelled)),
            Err(AssistantError::TooLong) => Ok(PromptResponse::new(StopReason::MaxTurnRequests)),
            Err(error) => Err(failure(error)),
        }
    }

    fn set(
        &self,
        request: SetSessionConfigOptionRequest,
    ) -> Result<SetSessionConfigOptionResponse, Error> {
        let session = self.session(&request.session_id)?;
        let SessionConfigOptionValue::ValueId { value } = request.value else {
            return Err(refused("unknown option"));
        };
        let id = value.to_string();
        if request.config_id.to_string() != MODEL {
            return Err(refused("unknown option"));
        }
        if id == ONLINE {
            self.check_online(&session.application)?;
        } else {
            let model = engine::chosen(&self.config.catalog, &id, Role::Conversation)
                .map_err(|error| refused(error.to_string()))?;
            if !self.config.store.is_present(model) {
                return Err(refused("this model is not on this computer"));
            }
        }
        let Ok(mut assistant) = session.assistant.try_lock() else {
            return Err(refused("a request is already in progress"));
        };
        let mut current = lock(&session.model);
        engine::switch(
            &self.config,
            &session.application,
            &mut assistant,
            &mut current,
            &id,
        )
        .map_err(failure)?;
        Ok(SetSessionConfigOptionResponse::new(self.options(&id)))
    }

    fn model(&self, id: &str) -> Result<&ModelCard, Error> {
        let model = self.config.catalog.get(id);
        model.map_err(|error| refused(error.to_string()))
    }

    fn download(&self, id: &str, link: &Connection) -> Result<ModelsResponse, Error> {
        let model = self.model(id)?;
        if self.config.page.is_some() {
            let chosen = Chosen::new(&self.config.catalog, &self.config.layered.settings);
            if chosen.map_err(failure)?.all().all(|own| own.id != id) {
                return Err(refused("a page downloads only the chosen models"));
            }
        }
        let stop = Stop::default();
        {
            let mut downloads = lock(&self.downloads);
            if downloads.contains_key(id) {
                return Err(refused("this download is already in progress"));
            }
            downloads.insert(id.to_string(), stop.clone());
        }
        let mut shown = 0;
        let done = self.config.store.download(model, &stop, &mut |present| {
            // One message per hundredth: enough for a progress bar.
            if present * 100 / model.bytes.max(1) > shown {
                shown = present * 100 / model.bytes.max(1);
                let progress = Progress {
                    id: id.to_string(),
                    present,
                    bytes: model.bytes,
                };
                let _ = link.send_notification(progress);
            }
        });
        lock(&self.downloads).remove(id);
        done.map_err(failure)?;
        self.models()
    }

    fn remove(&self, id: &str) -> Result<ModelsResponse, Error> {
        if self.config.page.is_some() {
            return Err(refused("the other applications use the same models"));
        }
        let model = self.model(id)?;
        self.config.store.remove(model).map_err(failure)?;
        self.models()
    }
}

/// The application gives its servers with their values: nothing is replaced here.
fn server_of(server: McpServer) -> Option<(String, Server)> {
    match server {
        McpServer::Stdio(own) => Some((
            own.name,
            Server::Command {
                command: own.command.to_string_lossy().into_owned(),
                args: own.args,
                env: own
                    .env
                    .into_iter()
                    .map(|own| (own.name, own.value))
                    .collect(),
            },
        )),
        McpServer::Http(own) => Some((
            own.name,
            Server::Http {
                url: own.url,
                headers: own
                    .headers
                    .into_iter()
                    .map(|own| (own.name, own.value))
                    .collect(),
            },
        )),
        _ => None,
    }
}

/// Works in its own thread: the connection stays free for the answers of the application.
fn answer<T: JsonRpcResponse + Send + 'static>(
    link: &Connection,
    responder: Responder<T>,
    work: impl FnOnce(&Connection) -> Result<T, Error> + Send + 'static,
) -> Result<(), Error> {
    let own = link.clone();
    link.spawn(async move {
        let done = tokio::task::spawn_blocking(move || work(&own)).await;
        responder.respond_with_result(done.unwrap_or_else(|error| Err(failure(error))))
    })
}

pub async fn serve(config: Config) -> anyhow::Result<()> {
    let server = Arc::new(Service {
        config,
        session: Mutex::default(),
        opened: Mutex::default(),
        cards: Arc::default(),
        served: Served::default(),
        has_forms: AtomicBool::new(false),
        downloads: Mutex::default(),
        application: Mutex::default(),
    });
    macro_rules! with {
        ($name:ident) => {
            let $name = server.clone();
        };
    }
    with!(first);
    with!(opened);
    with!(asked);
    with!(stopped);
    with!(changed);
    with!(listed);
    with!(downloaded);
    with!(cut);
    with!(removed);
    with!(loaded);
    with!(found);
    with!(deleted);
    with!(accepted);
    with!(withdrawn);
    let ended = Agent
        .v1()
        .name("local-assistant")
        .on_receive_request(
            async move |request: InitializeRequest, responder, _link| {
                let capabilities = json!(request.client_capabilities);
                let has_forms = capabilities
                    .pointer("/elicitation/form")
                    .is_some_and(|own| !own.is_null());
                first.has_forms.store(has_forms, Ordering::Relaxed);
                responder.respond(
                    InitializeResponse::new(request.protocol_version)
                        .agent_capabilities(
                            AgentCapabilities::new()
                                .load_session(true)
                                .session_capabilities(
                                    SessionCapabilities::new()
                                        .list(SessionListCapabilities::new())
                                        .delete(SessionDeleteCapabilities::new()),
                                )
                                .mcp_capabilities(McpCapabilities::new().http(true)),
                        )
                        .agent_info(Implementation::new(
                            "local-assistant",
                            env!("CARGO_PKG_VERSION"),
                        )),
                )
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |request: NewSessionRequest, responder, link: Connection| {
                let server = opened.clone();
                answer(&link, responder, move |link| {
                    Ok(server.open(request, None, link)?.0)
                })
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |request: LoadSessionRequest, responder, link: Connection| {
                let server = loaded.clone();
                answer(&link, responder, move |link| server.load(request, link))
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |request: ListSessionsRequest, responder, link: Connection| {
                let server = found.clone();
                answer(&link, responder, move |_| server.list(&request))
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |request: DeleteSessionRequest, responder, link: Connection| {
                let server = deleted.clone();
                answer(&link, responder, move |_| server.delete(&request))
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |request: PromptRequest, responder, link: Connection| {
                let server = asked.clone();
                let begun = server.session(&request.session_id).and_then(Session::begin);
                answer(&link, responder, move |link| {
                    server.prompt(request, begun?, link)
                })
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |request: SetSessionConfigOptionRequest, responder, link: Connection| {
                let server = changed.clone();
                answer(&link, responder, move |_| server.set(request))
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |_: ListModels, responder: Responder<ModelsResponse>, _link| {
                responder.respond_with_result(listed.models())
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |request: DownloadModel, responder, link: Connection| {
                let server = downloaded.clone();
                answer(&link, responder, move |link| {
                    server.download(&request.id, link)
                })
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |request: RemoveModel, responder: Responder<ModelsResponse>, _link| {
                responder.respond_with_result(removed.remove(&request.id))
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |request: AcceptOnline, responder, link: Connection| {
                let server = accepted.clone();
                answer(&link, responder, move |_| server.accept_online(&request))
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |request: RefuseOnline, responder, link: Connection| {
                let server = withdrawn.clone();
                answer(&link, responder, move |_| server.refuse_online(&request))
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_notification(
            async move |request: CancelNotification, _link| {
                if let Ok(session) = stopped.session(&request.session_id) {
                    session.stop();
                }
                Ok(())
            },
            agent_client_protocol::on_receive_notification!(),
        )
        .on_receive_notification(
            async move |request: StopDownload, _link| {
                if let Some(stop) = lock(&cut.downloads).get(&request.id) {
                    stop.stop();
                }
                Ok(())
            },
            agent_client_protocol::on_receive_notification!(),
        )
        .connect_to(Stdio::new())
        .await;
    server.close().await;
    server.served.close();
    Ok(ended?)
}
