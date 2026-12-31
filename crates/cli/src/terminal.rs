//! Commands of the terminal.
use std::{
    collections::{BTreeMap, HashMap},
    fs,
    io::Write,
    path::Path,
};

use anyhow::{Context, bail};
use local_assistant_core::{Application, AssistantError, Stop, shown, values::Values};
use local_assistant_library::{Library, application as library};
use local_assistant_models::ModelCard;
use rustyline::{DefaultEditor, error::ReadlineError};
use serde_json::{Value, json};
use tokio::runtime::Handle;

use crate::{
    McpAction, ModelAction, TalkOptions,
    config::{Config, read_json},
    desk::{Runner, Script, Terminal, on_one_line},
    engine::{self, Chosen, Opened},
    mcp::{self, Connected, Server, Servers, servers_in},
};

/// The actions of the MCP servers, or those of the example library.
struct Tools {
    servers: Option<Servers>,
    library: Option<Library>,
}

impl Runner for Tools {
    fn run(&mut self, action: &str, values: &Values) -> Result<String, String> {
        match (&self.servers, &mut self.library) {
            (Some(servers), _) if servers.has(action) => servers.run(action, values),
            (_, Some(library)) => library.run(action, values),
            _ => Err(format!("nothing executes {action}")),
        }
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
                problems.push(format!("{name}: {error:#}"));
                None
            }
        })
        .collect();
    let mut connected = Handle::current().block_on(mcp::connect(servers, config.language()));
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
    let missing = Chosen::new(&config.catalog, &config.layered.settings)?.missing(&config.store);
    if !missing.is_empty() {
        let sizes: Vec<_> = missing.iter().map(|model| described(model)).collect();
        bail!(
            "missing models:\n{}\nDownload them: local-assistant models download",
            sizes.join("\n")
        );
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
    let mut assistant = opened.join(config, application)?;
    if options.json {
        let mut script = Script {
            runner: &mut tools,
            allowed: options.allow,
        };
        let request = options.request.unwrap_or_default();
        let answer = assistant.ask(&request, &mut script, &Stop::default());
        Script::write(&match &answer {
            Ok(text) => json!({ "type": "answer", "value": text }),
            Err(error) => json!({ "type": "error", "value": error.to_string() }),
        });
        answer?;
        return Ok(());
    }
    let mut ask = |request: &str| {
        let stop = Stop::default();
        let watched = stop.clone();
        // Ctrl+C stops the request, not the program.
        let watch = Handle::current().spawn(async move {
            if tokio::signal::ctrl_c().await.is_ok() {
                watched.stop();
            }
        });
        let mut desk = Terminal {
            runner: &mut tools,
            language: config.language(),
            stop: stop.clone(),
        };
        let answer = assistant.ask(request, &mut desk, &stop);
        watch.abort();
        println!();
        answer
    };
    if let Some(request) = options.request {
        ask(&request)?;
        return Ok(());
    }
    println!(
        "{} — Ctrl+C stops a request, Ctrl+D closes.",
        on_one_line(&name)
    );
    let mut editor = DefaultEditor::new()?;
    loop {
        match editor.readline("> ") {
            Ok(line) if line.trim().is_empty() => {}
            Ok(line) => {
                // Kept in memory only: nothing is written on the computer.
                editor.add_history_entry(line.as_str())?;
                match ask(line.trim()) {
                    Ok(_) | Err(AssistantError::Stopped) => {}
                    Err(error) => eprintln!("{}", shown(&error.to_string())),
                }
            }
            Err(ReadlineError::Interrupted) => {}
            Err(ReadlineError::Eof) => return Ok(()),
            Err(error) => return Err(error.into()),
        }
    }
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
                chosen.missing(&config.store)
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
