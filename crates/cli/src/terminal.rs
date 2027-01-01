//! Commands of the terminal.
use std::{
    collections::{BTreeMap, HashMap},
    fs,
    io::Write,
    path::Path,
};

use anyhow::{Context, bail};
use local_assistant_core::{
    Application, Assistant, AssistantError, Language, Stop, conversation::Said, settings::ONLINE,
    shown, values::Values,
};
use local_assistant_library::{Library, application as library};
use local_assistant_models::ModelCard;
use rustyline::{DefaultEditor, error::ReadlineError};
use serde_json::{Value, json};
use tokio::runtime::Handle;

use crate::{
    ConversationAction, McpAction, ModelAction, OnlineAction, TalkOptions,
    config::{Config, read_json},
    desk::{Runner, Script, Terminal, on_one_line},
    engine::{self, Chosen, Opened},
    kept::{self, Place},
    mcp::{self, Connected, Server, Servers, servers_in},
    menu, online,
};

/// The actions of the MCP servers, or those of the example library.
struct Tools {
    servers: Option<Servers>,
    library: Option<Library>,
}

impl Runner for Tools {
    fn run(&mut self, action: &str, values: &Values) -> Result<String, String> {
        let served = self.servers.as_ref();
        let served = served.and_then(|servers| servers.run(action, values));
        served.unwrap_or_else(|| match &mut self.library {
            Some(library) => library.run(action, values),
            None => Err(format!("nothing executes {action}")),
        })
    }
}

fn read_application(file: &Path) -> anyhow::Result<Application> {
    let own = read_json(file)?.with_context(|| format!("{} does not exist", file.display()))?;
    serde_json::from_value(own).with_context(|| format!("{} is wrong", file.display()))
}

/// The servers of the person, started. A server without its secret does not block the others.
fn connect(config: &Config, servers: BTreeMap<String, Server>) -> Connected {
    let mut problems = Vec::new();
    let servers = servers
        .into_iter()
        .filter_map(|(name, server)| match server.expanded() {
            Ok(server) => Some((name, server)),
            Err(error) => {
                config.log.failed("server", &error);
                problems.push(format!("{name}: {error:#}"));
                None
            }
        })
        .collect();
    let mut connected =
        Handle::current().block_on(mcp::connect(servers, config.language(), &config.log));
    connected.problems.extend(problems);
    connected
}

/// Without a file and without a server, the terminal tries the example library.
fn tools(config: &Config, file: Option<&Path>) -> anyhow::Result<(Application, Tools)> {
    let own = file.map(read_application).transpose()?;
    let servers = servers_in(&read_json(&config.servers_file)?)?;
    if servers.is_empty() {
        let example = own.is_none().then(Library::new).transpose()?;
        let application = own.map_or_else(library, Ok)?;
        return Ok((
            application,
            Tools {
                servers: None,
                library: example,
            },
        ));
    }
    let connected = connect(config, servers);
    for problem in &connected.problems {
        eprintln!("{}", shown(problem));
    }
    let mut application = own.unwrap_or_else(engine::unnamed);
    application
        .actions
        .retain(|action| connected.servers.has(&action.id));
    application.extend(connected.actions);
    Ok((
        application,
        Tools {
            servers: Some(connected.servers),
            library: None,
        },
    ))
}

pub fn talk(config: &Config, options: TalkOptions) -> anyhow::Result<()> {
    let missing = Chosen::new(&config.catalog, &config.layered.settings)?.missing(&config.store)?;
    if !missing.is_empty() {
        let sizes: Vec<_> = missing.iter().map(|model| described(model)).collect();
        bail!(
            "missing models:\n{}\nDownload them: local-assistant models download",
            sizes.join("\n")
        );
    }
    if online::is_chosen(config) {
        online::service(config)?;
    }
    // The models open while the servers of the person start.
    let mut opened = Opened::default();
    let (application, mut tools) = std::thread::scope(|scope| {
        let models = scope.spawn(|| opened.open(config));
        let tools = tools(config, options.application.as_deref());
        let models = models.join();
        models.unwrap_or_else(|_| bail!("the models stopped"))?;
        tools
    })?;
    let name = application.name.clone();
    if online::is_chosen(config) && !agreed(config, &name)? {
        bail!("the online model is not accepted: nothing was sent");
    }
    let mut assistant = opened.join(config, application)?;
    let mut place = Place::new(&name);
    if let Some(own) = &options.resume {
        let (former, conversation) = Place::open(config, own, &name)?;
        place = former;
        assistant.resume(conversation)?;
    }
    if options.json {
        let mut script = Script {
            runner: &mut tools,
            allowed: options.allow,
        };
        let request = options.request.unwrap_or_default();
        let answer = config
            .log
            .ask(&mut assistant, &request, &mut script, &Stop::default());
        Script::write(&match &answer {
            Ok(text) => json!({ "type": "answer", "value": text }),
            Err(error) => json!({ "type": "error", "value": error.to_string() }),
        });
        kept(config, &mut place, &assistant)?;
        answer?;
        return Ok(());
    }
    if let Some(request) = options.request {
        let answer = answer(config, &mut assistant, &mut tools, &request);
        kept(config, &mut place, &assistant)?;
        answer?;
        return Ok(());
    }
    println!(
        "{} — /help shows the commands, Ctrl+C stops a request, Ctrl+D closes.",
        on_one_line(&name)
    );
    let mut model = config.layered.settings.models.conversation.clone();
    let mut editor = DefaultEditor::new()?;
    loop {
        match editor.readline("> ") {
            Ok(line) if line.trim().is_empty() => {}
            Ok(line) => {
                // Kept in memory only: nothing is written on the computer.
                editor.add_history_entry(line.as_str())?;
                let done = match line.trim().strip_prefix('/') {
                    Some("new") => {
                        place = Place::new(&name);
                        begin(config, &mut assistant)
                    }
                    Some("conversations") => resume(config, &mut assistant, &mut place),
                    Some(line) => command(config, &name, &mut assistant, &mut model, line),
                    None => match answer(config, &mut assistant, &mut tools, line.trim()) {
                        Ok(_) | Err(AssistantError::Stopped) => Ok(()),
                        Err(error) => Err(error.into()),
                    }
                    .and(kept(config, &mut place, &assistant)),
                };
                if let Err(error) = done {
                    eprintln!("{}", shown(&format!("{error:#}")));
                }
            }
            Err(ReadlineError::Interrupted) => {}
            Err(ReadlineError::Eof) => return Ok(()),
            Err(error) => return Err(error.into()),
        }
    }
}

/// One request, from its text to its answer.
fn answer(
    config: &Config,
    assistant: &mut Assistant,
    tools: &mut Tools,
    request: &str,
) -> Result<String, AssistantError> {
    let stop = Stop::default();
    let watched = stop.clone();
    // Ctrl+C stops the request, not the program.
    let watch = Handle::current().spawn(async move {
        if tokio::signal::ctrl_c().await.is_ok() {
            watched.stop();
        }
    });
    let mut desk = Terminal {
        runner: tools,
        language: config.language(),
        stop: stop.clone(),
    };
    let answer = config.log.ask(assistant, request, &mut desk, &stop);
    watch.abort();
    println!();
    answer
}

const COMMANDS: &str = "/model  changes the conversation model
/new  begins another conversation, and erases this one if it is not kept
/conversations  continues a kept conversation
/settings  shows the settings
/help  shows this list";

/// A line that starts with `/`. The model never receives it.
fn command(
    config: &Config,
    application: &str,
    assistant: &mut Assistant,
    model: &mut String,
    line: &str,
) -> anyhow::Result<()> {
    let (name, value) = line.split_once(' ').unwrap_or((line, ""));
    match name {
        "model" => change_model(config, application, assistant, model, value.trim()),
        "settings" => settings(config),
        _ => {
            println!("{COMMANDS}");
            Ok(())
        }
    }
}

/// Shows what leaves the computer, and asks the person. The answer is kept for this application.
pub fn agreed(config: &Config, application: &str) -> anyhow::Result<bool> {
    if online::is_accepted(config, application)? {
        return Ok(true);
    }
    let warning = online::warning(config)?;
    println!("{}", shown(&warning.text));
    if !menu::is_possible() {
        bail!("only a person at the terminal can accept an online model");
    }
    let (question, choices, help, secret) = match config.language() {
        Language::En => (
            "Accept?",
            ["No", "Yes"],
            "Arrows: move · Enter: choose · Escape: no",
            [
                "Key of the service (empty: none):",
                "Key of the service (empty: keep the present one):",
            ],
        ),
        Language::Fr => (
            "Accepter ?",
            ["Non", "Oui"],
            "Flèches : se déplacer · Entrée : choisir · Échap : non",
            [
                "Clé du service (vide : aucune) :",
                "Clé du service (vide : garder l'actuelle) :",
            ],
        ),
    };
    if menu::one(question, &choices.map(String::from), help, &Stop::default()) != Some(1) {
        return Ok(false);
    }
    let secret = secret[usize::from(warning.has_key)];
    let key = inquire::Password::new(secret).without_confirmation();
    let Some(key) = key.prompt_skippable()? else {
        return Ok(false);
    };
    online::accept(config, application, &warning.address, Some(&key))?;
    Ok(true)
}

fn begin(config: &Config, assistant: &mut Assistant) -> anyhow::Result<()> {
    assistant.clear()?;
    println!(
        "{}",
        if config.layered.settings.conversation.keep {
            "The conversation is kept. Another one begins."
        } else {
            "The conversation is erased."
        }
    );
    Ok(())
}

/// Keeps the conversation, if the settings ask for it.
fn kept(config: &Config, place: &mut Place, assistant: &Assistant) -> anyhow::Result<()> {
    let done = place.save(config, assistant.kept());
    done.inspect_err(|error| config.log.failed("notKept", error))
}

/// The person chooses a conversation of this application, and reads it again.
fn resume(config: &Config, assistant: &mut Assistant, place: &mut Place) -> anyhow::Result<()> {
    let all: Vec<_> = kept::list(config)?
        .into_iter()
        .filter(|own| {
            let about = own.about.as_ref();
            about.is_some_and(|about| about.application == place.application)
        })
        .collect();
    let lines: Vec<_> = all.iter().map(summary).collect();
    if lines.is_empty() {
        println!("No conversation is kept (setting conversation.keep).");
        return Ok(());
    }
    if !menu::is_possible() {
        println!("{}", lines.join("\n"));
        return Ok(());
    }
    let help = "Arrows: move · Enter: choose · Escape: stay here";
    let Some(index) = menu::one("Conversation", &lines, help, &Stop::default()) else {
        return Ok(());
    };
    let (own, conversation) = Place::open(config, &all[index].id, &place.application)?;
    for said in &conversation.said {
        match said {
            Said::Person(text) => println!("> {}", shown(text)),
            Said::Assistant(text) => println!("{}\n", shown(text)),
        }
    }
    // First: whatever happens next, nothing goes in the former file.
    *place = own;
    Ok(assistant.resume(conversation)?)
}

fn summary(own: &kept::Summary) -> String {
    let text = own.about.as_ref().map_or_else(
        || "damaged".to_string(),
        |about| {
            let day = about.changed.strftime("%Y-%m-%d %H:%M");
            format!("{day} — {}: {}", about.application, about.title)
        },
    );
    on_one_line(&format!("{} — {text}", own.id))
}

pub fn conversations(config: &Config, action: Option<ConversationAction>) -> anyhow::Result<()> {
    if let Some(ConversationAction::Delete { conversations }) = action {
        for id in conversations {
            if !kept::delete(config, &id)? {
                bail!("no conversation has the name {id}");
            }
        }
        return Ok(());
    }
    for own in kept::list(config)? {
        println!("{}", summary(&own));
    }
    Ok(())
}

/// Applications that use an online model. The person can withdraw each agreement.
pub fn online(config: &Config, action: Option<OnlineAction>) -> anyhow::Result<()> {
    if let Some(OnlineAction::Refuse { application }) = action {
        return online::refuse(config, &application);
    }
    for (application, services) in online::accepted(config)? {
        println!(
            "{}",
            shown(&format!("{application}: {}", services.join(", ")))
        );
    }
    Ok(())
}

fn change_model(
    config: &Config,
    application: &str,
    assistant: &mut Assistant,
    current: &mut String,
    wanted: &str,
) -> anyhow::Result<()> {
    if config.layered.is_locked("models.conversation") {
        bail!("the application chose the model: {current}");
    }
    let present: Vec<_> = engine::present(config).collect();
    let is_known = |id: &str| {
        present.iter().any(|model| model.id == id) || (id == ONLINE && online::is_allowed(config))
    };
    let mut lines: Vec<_> = present.iter().map(|model| described(model)).collect();
    let mut ids: Vec<_> = present.iter().map(|model| model.id.clone()).collect();
    if online::is_allowed(config) {
        let own = &config.layered.settings.online;
        lines.push(format!(
            "{ONLINE} — {}, {}",
            own.model,
            online::service(config)?
        ));
        ids.push(ONLINE.to_string());
    }
    let wanted = if !wanted.is_empty() {
        wanted.to_string()
    } else if menu::is_possible() {
        let help = "Arrows: move · Enter: choose · Escape: keep the present one";
        match menu::one(current, &lines, help, &Stop::default()) {
            Some(index) => ids[index].clone(),
            None => return Ok(()),
        }
    } else {
        for (id, line) in ids.iter().zip(&lines) {
            let mark = if id == current { "*" } else { " " };
            println!("{mark} {line}");
        }
        return Ok(());
    };
    if !is_known(&wanted) {
        bail!("{wanted} is not a conversation model of this computer: see local-assistant models");
    }
    if wanted == ONLINE && !agreed(config, application)? {
        bail!("the online model is not accepted: {current} stays");
    }
    if wanted != *current || !assistant.is_open() {
        engine::switch(config, application, assistant, current, &wanted)?;
    }
    println!("{current}");
    Ok(())
}

fn described(model: &ModelCard) -> String {
    let size = model.bytes as f64 / 1e9;
    format!(
        "{} — {}, {}, {}, {size:.2} GB",
        model.id, model.name, model.publisher, model.license
    )
}

pub fn models(config: &Config, action: Option<ModelAction>) -> anyhow::Result<()> {
    let chosen = Chosen::new(&config.catalog, &config.layered.settings)?;
    match action {
        None => {
            println!("{}", config.store.folder().display());
            for model in config.catalog.models() {
                let is_chosen = chosen.all().any(|own| own.id == model.id);
                let mark = if is_chosen { "*" } else { " " };
                let state = if config.store.is_present(model) {
                    "present"
                } else {
                    "absent"
                };
                println!("{mark} {} — {state}", described(model));
            }
        }
        Some(ModelAction::Download { models }) => {
            let models: Vec<_> = if models.is_empty() {
                chosen.missing(&config.store)?
            } else {
                models
                    .iter()
                    .map(|id| config.catalog.get(id))
                    .collect::<Result<_, _>>()?
            };
            for model in models {
                println!("{}", described(model));
                let mut shown = None;
                let path = config
                    .store
                    .download(model, &Stop::default(), &mut |present| {
                        let part = present * 100 / model.bytes.max(1);
                        if shown != Some(part) {
                            shown = Some(part);
                            print!("\r{part} %");
                            let _ = std::io::stdout().flush();
                        }
                    })?;
                println!("\r{}", path.display());
            }
        }
        Some(ModelAction::Remove { model }) => config.store.remove(config.catalog.get(&model)?)?,
    }
    Ok(())
}

pub fn search(config: &Config, request: &str, file: Option<&Path>) -> anyhow::Result<()> {
    // The file alone is enough: a search executes nothing.
    let application = match file {
        Some(file) => read_application(file)?,
        None => tools(config, None)?.0,
    };
    println!(
        "{}",
        shown(&engine::open_only_search(config, application)?.search(request)?)
    );
    Ok(())
}

pub fn mcp(config: &Config, action: Option<McpAction>) -> anyhow::Result<()> {
    let mut file = read_json(&config.servers_file)?;
    // The entries of another assistant can have other fields: they stay as they are.
    let servers = servers_in(&file)?;
    match action {
        None => {
            let connected = connect(config, servers);
            for action in &connected.actions {
                let line = format!("{} ({:?}) — {}", action.id, action.operation, action.title);
                println!("{}", on_one_line(&line));
            }
            for problem in &connected.problems {
                println!("✗ {}", shown(problem));
            }
            return Ok(());
        }
        Some(McpAction::Add { name, url, command }) => {
            let mut command = command.into_iter();
            let server = match (url, command.next()) {
                (Some(url), _) => Server::Http {
                    url,
                    headers: HashMap::new(),
                },
                (None, Some(own)) => Server::Command {
                    command: own,
                    args: command.collect(),
                    env: HashMap::new(),
                },
                (None, None) => bail!("give a command or --url"),
            };
            let own = file.get_or_insert_with(|| json!({}));
            own["mcpServers"][name] = serde_json::to_value(server)?;
        }
        // Served apart, without a terminal.
        Some(McpAction::Connect { .. }) => return Ok(()),
        Some(McpAction::Remove { name }) => {
            file.as_mut()
                .and_then(|file| {
                    file.get_mut("mcpServers")?
                        .as_object_mut()?
                        .shift_remove(&name)
                })
                .with_context(|| format!("no server has the name {name}"))?;
        }
    }
    save(&config.servers_file, &file.unwrap_or_default())
}

fn save(file: &Path, value: &Value) -> anyhow::Result<()> {
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    fs::write(file, serde_json::to_string_pretty(value)?)?;
    println!("{}", file.display());
    Ok(())
}

pub fn settings(config: &Config) -> anyhow::Result<()> {
    println!("{}", config.settings_file.display());
    println!("{}", config.log.file.display());
    println!(
        "{}",
        serde_json::to_string_pretty(&config.layered.settings)?
    );
    for (name, origin) in &config.layered.origins {
        println!("{name}: {origin:?}");
    }
    for name in &config.layered.ignored {
        println!("{name}: locked by the application");
    }
    Ok(())
}
