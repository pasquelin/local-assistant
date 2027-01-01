//! Serves one application on the standard input and output, with the Agent Client Protocol.
//! The application executes its actions and shows the cards: the engine only asks.
use std::{
    collections::{BTreeMap, HashMap},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use agent_client_protocol::{
    Agent, Client, Error, JsonRpcNotification, JsonRpcRequest, JsonRpcResponse, Stdio,
    v1::{
        ConnectionTo, Responder,
        schema::{
            AgentCapabilities, CancelNotification, ContentBlock, ContentChunk,
            CreateElicitationRequest, DeleteSessionRequest, DeleteSessionResponse,
            ElicitationAction, ElicitationFormMode, ElicitationSchema, ElicitationSessionScope,
            Implementation, InitializeRequest, InitializeResponse, ListSessionsRequest,
            ListSessionsResponse, LoadSessionRequest, LoadSessionResponse, McpCapabilities,
            McpServer, NewSessionRequest, NewSessionResponse, PermissionOption,
            PermissionOptionKind, PromptRequest, PromptResponse, RequestPermissionOutcome,
            RequestPermissionRequest, SessionCapabilities, SessionConfigOption,
            SessionConfigOptionValue, SessionConfigSelectOption, SessionDeleteCapabilities,
            SessionId, SessionInfo, SessionListCapabilities, SessionNotification, SessionUpdate,
            SetSessionConfigOptionRequest, SetSessionConfigOptionResponse, StopReason, ToolCall,
            ToolCallContent, ToolCallStatus, ToolCallUpdate, ToolCallUpdateFields, ToolKind,
        },
    },
};
use local_assistant_core::{
    Application, Approval, ApprovalReply, Assistant, AssistantError, Event, Host, Language,
    Question, Stop,
    conversation::Said,
    roles::OnlineUse,
    settings::ONLINE,
    shown,
    values::{Values, plain},
};
use local_assistant_models::{ModelCard, Role};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use tokio::runtime::Handle;

use crate::{
    config::Config,
    desk::{card_lines, now, on_one_line},
    engine::{self, Chosen, Opened},
    kept::{self, Place},
    mcp::{self, Server, Servers},
    online,
    outer::{Person, Served},
};

/// Description of the application, in the `_meta` of `session/new`.
const APPLICATION: &str = "local-assistant/application";
/// Name of the application, in the `_meta` of `session/list`.
const NAME: &str = "local-assistant/name";
/// Whole approval card, in the `_meta` of the form.
const APPROVAL: &str = "local-assistant/approval";
/// The questions, in the `_meta` of their form.
const QUESTIONS: &str = "local-assistant/questions";
const MODEL: &str = "model";
/// Session of the cards that another assistant asks for.
const OUTER: &str = "outer";
const ANSWER: &str = "answer";
/// A stop is seen at this rhythm while a card is open.
pub const WATCH: Duration = Duration::from_millis(50);

/// Asks the application to execute one of its actions.
#[derive(Clone, Debug, Serialize, Deserialize, JsonRpcRequest)]
#[request(method = "_local-assistant/run", response = RunResponse)]
#[serde(rename_all = "camelCase")]
struct RunRequest {
    session_id: SessionId,
    action: String,
    values: Values,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonRpcResponse)]
#[serde(rename_all = "camelCase")]
struct RunResponse {
    text: String,
    #[serde(default)]
    is_error: bool,
}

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

/// The conversation leaves the computer for this request.
#[derive(Clone, Debug, Serialize, Deserialize, JsonRpcNotification)]
#[notification(method = "_local-assistant/online")]
#[serde(rename_all = "camelCase")]
struct UsesOnline {
    session_id: SessionId,
    address: String,
    model: String,
}

/// The person must know that the assistant does not remember everything.
#[derive(Clone, Debug, Serialize, Deserialize, JsonRpcNotification)]
#[notification(method = "_local-assistant/forgotten")]
#[serde(rename_all = "camelCase")]
struct Forgotten {
    session_id: SessionId,
    count: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonRpcNotification)]
#[notification(method = "_local-assistant/card-closed")]
#[serde(rename_all = "camelCase")]
struct CardClosed {
    session_id: SessionId,
}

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

pub type Connection = ConnectionTo<Client>;

fn failure(error: impl std::fmt::Display) -> Error {
    Error::internal_error().data(error.to_string())
}

fn refused(reason: impl Into<Value>) -> Error {
    Error::invalid_params().data(reason.into())
}

/// A thread that stopped in the middle must not block the next request.
pub fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(PoisonError::into_inner)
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
    fn close(&self) {
        let session = lock(&self.session).take();
        if let Some(session) = session {
            session.stop();
        }
        lock(&self.downloads).values().for_each(Stop::stop);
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

/// Gives the turns in the order of the requests: the conversation does not wait for all the cards
/// of another assistant.
pub type Turns = tokio::sync::Mutex<()>;

/// The person, behind the application.
pub struct Remote<'a> {
    link: &'a Connection,
    /// Taken while a card is open: the person reads one card at a time.
    cards: &'a Turns,
    id: SessionId,
    servers: Option<&'a Servers>,
    stop: Stop,
    has_forms: bool,
    language: Language,
    calls: usize,
}

/// One value of a card, in the few types that a form accepts.
fn property(label: &str, value: &Value, schema: &Map<String, Value>) -> Value {
    let kind = match value {
        Value::Bool(_) => "boolean",
        Value::Number(number) if number.is_i64() || number.is_u64() => {
            // A length of 2 stays a number if the action accepts 2.5.
            if schema.get("type") == Some(&json!("number")) {
                "number"
            } else {
                "integer"
            }
        }
        Value::Number(_) => "number",
        _ => "string",
    };
    let mut own = json!({ "type": kind, "title": on_one_line(label), "default": value });
    // A form accepts fewer limits than a JSON Schema. The engine checks the value again after it.
    let whole = |value: &Value| value.as_i64().map(Value::from);
    for (name, limit) in schema {
        let limit = match (name.as_str(), kind) {
            ("description", _) => limit.is_string().then(|| limit.clone()),
            ("minimum" | "maximum", "integer") => whole(limit),
            ("minimum" | "maximum", "number") => limit.is_number().then(|| limit.clone()),
            ("minLength" | "maxLength", "string") => whole(limit),
            ("enum", "string") => limit.as_array().map(|all| {
                all.iter()
                    .filter(|choice| choice.is_string())
                    .cloned()
                    .collect()
            }),
            _ => None,
        };
        if let Some(limit) = limit {
            own[name] = limit;
        }
    }
    own
}

fn form(properties: Map<String, Value>) -> Result<ElicitationSchema, Error> {
    let required: Vec<_> = properties.keys().collect();
    serde_json::from_value(
        json!({ "type": "object", "required": required, "properties": properties }),
    )
    .map_err(failure)
}

impl<'a> Remote<'a> {
    /// The person, for another assistant than the one of the application.
    pub fn outer(
        link: &'a Connection,
        cards: &'a Turns,
        stop: Stop,
        has_forms: bool,
        language: Language,
    ) -> Self {
        Self {
            link,
            cards,
            id: SessionId::new(OUTER),
            servers: None,
            stop,
            has_forms,
            language,
            calls: 0,
        }
    }
}

impl Remote<'_> {
    /// Waits for the application, or for the stop of the person.
    fn wait<T>(&self, answer: impl Future<Output = Result<T, Error>>) -> Result<T, Error> {
        Handle::current().block_on(async {
            tokio::select! {
                // A card answered after a stop is a no.
                biased;
                () = async { while !self.stop.is_stopped() { tokio::time::sleep(WATCH).await } } => {
                    Err(refused("stopped"))
                }
                answer = answer => answer,
            }
        })
    }

    /// Shows a card, after the end of the one that is open.
    fn card<R: JsonRpcRequest>(&self, request: R) -> Result<R::Response, Error> {
        let _turn = self.wait(async { Ok(self.cards.lock().await) })?;
        let reply = self.wait(self.link.send_request(request).block_task());
        if self.servers.is_none() && self.stop.is_stopped() {
            // The other assistant left, or no longer waits. The application knows the stops of its own requests.
            let session_id = self.id.clone();
            let _ = self.link.send_notification(CardClosed { session_id });
        }
        reply
    }

    fn tell(&self, update: SessionUpdate) {
        // A closed application is seen at the next question.
        let _ = self
            .link
            .send_notification(SessionNotification::new(self.id.clone(), update));
    }

    fn show(
        &self,
        text: String,
        properties: Map<String, Value>,
        meta: Map<String, Value>,
    ) -> Result<Option<Values>, Error> {
        let scope = ElicitationSessionScope::new(self.id.clone());
        let mode = ElicitationFormMode::new(scope, form(properties)?);
        let request = CreateElicitationRequest::new(mode, text).meta(meta);
        let reply = self.card(request)?;
        // Without a clear yes, the answer is no.
        let ElicitationAction::Accept(accepted) = reply.action else {
            return Ok(None);
        };
        let content =
            serde_json::to_value(accepted.content.unwrap_or_default()).map_err(failure)?;
        Ok(content.as_object().cloned())
    }

    /// For an application without forms: yes or no, without correction.
    fn permit(
        &self,
        approval: &Approval,
        text: String,
        meta: Map<String, Value>,
    ) -> Result<bool, Error> {
        let fields = ToolCallUpdateFields::new()
            .title(on_one_line(&approval.action))
            .content(vec![ToolCallContent::from(text)]);
        let options = vec![
            PermissionOption::new("accept", "✓", PermissionOptionKind::AllowOnce),
            PermissionOption::new("refuse", "✗", PermissionOptionKind::RejectOnce),
        ];
        let call = ToolCallUpdate::new(self.call(), fields);
        let request = RequestPermissionRequest::new(self.id.clone(), call, options).meta(meta);
        let reply = self.card(request)?;
        Ok(match reply.outcome {
            RequestPermissionOutcome::Selected(chosen) => chosen.option_id.to_string() == "accept",
            _ => false,
        })
    }

    fn call(&self) -> String {
        format!("call-{}", self.calls)
    }
}

impl Host for Remote<'_> {
    fn run(&mut self, action: &str, values: &Values) -> Result<String, String> {
        if let Some(answer) = self.servers.and_then(|own| own.run(action, values)) {
            return answer;
        }
        let request = RunRequest {
            session_id: self.id.clone(),
            action: action.to_string(),
            values: values.clone(),
        };
        // Not cut by a stop: the person must know if the change is done.
        let answer = Handle::current()
            .block_on(self.link.send_request(request).block_task())
            .map_err(|error| {
                format!("{error}. If it was a change, it may be done: read before you do it again")
            })?;
        if answer.is_error {
            Err(answer.text)
        } else {
            Ok(answer.text)
        }
    }

    fn approve(&mut self, approval: &Approval) -> ApprovalReply {
        let meta = Map::from_iter([(APPROVAL.to_string(), json!(approval))]);
        let reply = if self.has_forms {
            let properties = approval
                .fields
                .iter()
                .map(|field| {
                    (
                        field.name.clone(),
                        property(&field.label, &field.value, &field.schema),
                    )
                })
                .collect();
            self.show(
                card_lines(approval, self.language, false).join("\n"),
                properties,
                meta,
            )
        } else {
            self.permit(
                approval,
                card_lines(approval, self.language, true).join("\n"),
                meta,
            )
            .map(|is_accepted| is_accepted.then(Values::new))
        };
        match reply {
            Ok(Some(edits)) => ApprovalReply::Granted(edits),
            Ok(None) | Err(_) => ApprovalReply::Refused,
        }
    }

    fn ask(&mut self, questions: &[Question]) -> Option<Vec<Vec<String>>> {
        if !self.has_forms {
            // The model then writes its question as its answer.
            return None;
        }
        let name = |index: usize| match index {
            0 => ANSWER.to_string(),
            _ => format!("{ANSWER}-{}", index + 1),
        };
        let properties = questions.iter().enumerate().map(|(index, own)| {
            let title = on_one_line(&own.question);
            let mut value = json!({ "type": "string" });
            if !own.choices.is_empty() {
                value["enum"] = json!(own.choices);
            }
            let property = if own.is_multiple {
                json!({ "type": "array", "title": title, "items": value })
            } else {
                value["title"] = title.into();
                value
            };
            (name(index), property)
        });
        let texts: Vec<_> = questions.iter().map(|own| own.question.as_str()).collect();
        let meta = Map::from_iter([(QUESTIONS.to_string(), json!(questions))]);
        let reply = self
            .show(texts.join("\n"), properties.collect(), meta)
            .ok()??;
        let answers = (0..questions.len()).map(|index| match reply.get(&name(index)) {
            Some(Value::Array(own)) => own.iter().map(plain).collect(),
            own => own.map(plain).into_iter().collect(),
        });
        Some(answers.collect())
    }

    fn event(&mut self, event: Event) {
        match event {
            Event::Text(text) => {
                self.tell(SessionUpdate::AgentMessageChunk(ContentChunk::new(
                    text.into(),
                )));
            }
            Event::Started(step) => {
                self.calls += 1;
                let kind = if step.is_change {
                    ToolKind::Edit
                } else {
                    ToolKind::Read
                };
                let call = ToolCall::new(self.call(), on_one_line(&step.title))
                    .kind(kind)
                    .status(ToolCallStatus::InProgress)
                    .raw_input(
                        json!({ "tool": step.tool, "action": step.action, "values": step.values }),
                    );
                self.tell(SessionUpdate::ToolCall(call));
            }
            Event::Ended { is_done, answer } => {
                let status = if is_done {
                    ToolCallStatus::Completed
                } else {
                    ToolCallStatus::Failed
                };
                let fields = ToolCallUpdateFields::new()
                    .status(status)
                    .content(vec![ToolCallContent::from(answer)]);
                self.tell(SessionUpdate::ToolCallUpdate(ToolCallUpdate::new(
                    self.call(),
                    fields,
                )));
            }
            Event::Online(OnlineUse { address, model, .. }) => {
                let _ = self.link.send_notification(UsesOnline {
                    session_id: self.id.clone(),
                    address,
                    model,
                });
            }
            Event::Forgotten(count) => {
                let session_id = self.id.clone();
                let _ = self.link.send_notification(Forgotten { session_id, count });
            }
        }
    }

    fn now(&self) -> String {
        now()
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
    server.close();
    server.served.close();
    Ok(ended?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_form_carries_any_schema_of_a_value() {
        let own = |value, schema: Value| {
            let schema = schema.as_object().cloned().unwrap_or_default();
            property("Value", &value, &schema)
        };
        let size = own(
            json!("short"),
            json!({ "type": ["string", "null"], "enum": ["short", "long", null] }),
        );
        assert_eq!(size["enum"], json!(["short", "long"]));
        let label = property("a\u{202e}\nb", &json!(""), &Map::new());
        assert_eq!(label["title"], "a� ⏎ b");
        let days = own(
            json!(2),
            json!({ "type": "integer", "minimum": 0.5, "maximum": 30 }),
        );
        assert_eq!((days.get("minimum"), &days["maximum"]), (None, &json!(30)));
        let fields = [
            ("size", size),
            ("days", days),
            ("urgent", own(json!(true), json!({}))),
        ];
        assert!(
            form(
                fields
                    .map(|(name, own)| (name.to_string(), own))
                    .into_iter()
                    .collect()
            )
            .is_ok()
        );
    }
}
