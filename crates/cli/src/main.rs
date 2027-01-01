//! `local-assistant`: the assistant in a terminal, or behind an application (ACP).

mod acp;
mod bench;
mod config;
mod desk;
mod engine;
mod kept;
mod log;
mod mcp;
mod menu;
mod online;
mod outer;
mod page;
mod remote;
mod room;
mod terminal;

use std::{path::PathBuf, time::Duration};

use clap::{Args, Parser, Subcommand};
use serde_json::{Value, json};

#[derive(Parser)]
#[command(version, about)]
struct Command {
    #[command(flatten)]
    common: Common,
    #[command(subcommand)]
    action: Option<Action>,
    #[command(flatten)]
    talk: TalkOptions,
}

#[derive(Args, Clone, Default)]
struct Common {
    /// Settings of the application: a file, or JSON
    #[arg(long, value_name = "FILE OR JSON")]
    settings: Option<String>,
    /// Changes one setting: models.conversation=qwen3.5-4b
    #[arg(long, value_name = "NAME=VALUE")]
    set: Vec<String>,
}

impl Common {
    /// The same options, for another start of the program.
    fn again(self) -> Vec<String> {
        let settings = self.settings.map(|own| format!("--settings={own}"));
        let set = self.set.into_iter().map(|own| format!("--set={own}"));
        settings.into_iter().chain(set).collect()
    }
}

#[derive(Args)]
struct TalkOptions {
    /// Answers this request, then stops
    request: Option<String>,
    /// Continues a kept conversation
    #[arg(long, value_name = "CONVERSATION")]
    resume: Option<String>,
    /// Description of the application: name, purpose, vocabulary, documents
    #[arg(long, value_name = "FILE")]
    application: Option<PathBuf>,
    /// Writes each event as JSON. Without a person, every change is refused
    #[arg(long, requires = "request")]
    json: bool,
    /// With --json: action that can run without a person. Never applies to a final danger
    #[arg(long, value_name = "ACTION", requires = "json")]
    allow: Vec<String>,
}

#[derive(Subcommand)]
enum Action {
    /// Shows, downloads or removes models
    Models {
        #[command(subcommand)]
        action: Option<ModelAction>,
    },
    /// Shows the actions close to a request
    Search {
        request: String,
        /// Description of the application
        #[arg(long, value_name = "FILE")]
        application: Option<PathBuf>,
    },
    /// Adds, removes or checks the MCP servers of the person
    Mcp {
        #[command(subcommand)]
        action: Option<McpAction>,
    },
    /// Shows or deletes the kept conversations
    Conversations {
        #[command(subcommand)]
        action: Option<ConversationAction>,
    },
    /// Shows the applications that use an online model
    Online {
        #[command(subcommand)]
        action: Option<OnlineAction>,
    },
    /// Shows the settings, and where those that changed come from
    Settings,
    /// Measures quality and speed with the example library
    Bench {
        /// Sets to run. All by default
        sets: Vec<String>,
        /// Runs only the first requests of each set
        #[arg(long, value_name = "NUMBER")]
        first: Option<usize>,
        /// Shows the conversation of each failure
        #[arg(long)]
        details: bool,
    },
    /// Serves an application on the standard input and output (Agent Client Protocol)
    Acp {
        /// Web page that uses the program, through `page`
        #[arg(long, hide = true)]
        page: Option<String>,
    },
    /// Lets one web page use the assistant of this computer
    Page {
        /// Address of the page
        address: String,
        /// Port of the service. By default, a free one
        #[arg(long, default_value_t = 0)]
        port: u16,
    },
}

#[derive(Subcommand)]
enum ModelAction {
    /// Downloads the models chosen in the settings, or the given ones
    Download { models: Vec<String> },
    /// Deletes a model from this computer
    Remove { model: String },
}

#[derive(Subcommand)]
enum ConversationAction {
    /// Deletes the given conversations
    Delete {
        #[arg(required = true)]
        conversations: Vec<String>,
    },
}

#[derive(Subcommand)]
enum OnlineAction {
    /// An application no longer uses an online model. Erases a key that no longer serves
    Refuse { application: String },
}

#[derive(Subcommand)]
enum McpAction {
    /// Adds a server: a command, or an address
    Add {
        name: String,
        /// Address of a server already started
        #[arg(long, conflicts_with = "command")]
        url: Option<String>,
        #[arg(
            trailing_var_arg = true,
            allow_hyphen_values = true,
            required_unless_present = "url"
        )]
        command: Vec<String>,
    },
    Remove {
        name: String,
    },
    /// Gives the actions of an open application to another assistant, which starts this command
    Connect {
        /// Name of the application
        application: String,
    },
}

/// A task that waits for a closed application or a silent network must not keep the program open.
const LAST_TASKS: Duration = Duration::from_secs(2);

fn main() -> anyhow::Result<()> {
    let runtime = tokio::runtime::Runtime::new()?;
    let done = runtime.block_on(run());
    runtime.shutdown_timeout(LAST_TASKS);
    done
}

async fn run() -> anyhow::Result<()> {
    let command = Command::parse();
    let is_served = matches!(
        command.action,
        Some(Action::Acp { .. } | Action::Page { .. })
    );
    let mut config = config::Config::read(&command.common, is_served)?;
    if matches!(command.action, None | Some(Action::Acp { .. })) {
        for warning in config.log.warnings() {
            eprintln!("{warning}");
        }
        let version = env!("CARGO_PKG_VERSION");
        let details = json!({ "version": version, "system": std::env::consts::OS });
        config.log.write("start", details, || Value::Null);
    }
    match command.action {
        Some(Action::Acp { page }) => {
            if let Some(page) = page {
                config.serve_page(page);
            }
            acp::serve(config).await
        }
        Some(Action::Page { address, port }) => {
            page::serve(config, &address, port, command.common.again()).await
        }
        Some(Action::Mcp {
            action: Some(McpAction::Connect { application }),
        }) => outer::connect(&config, application).await,
        // The engine waits for the person and for the model: it keeps its own thread.
        action => {
            tokio::task::spawn_blocking(move || match action {
                None => terminal::talk(&config, command.talk),
                Some(Action::Models { action }) => terminal::models(&config, action),
                Some(Action::Search {
                    request,
                    application,
                }) => terminal::search(&config, &request, application.as_deref()),
                Some(Action::Mcp { action }) => terminal::mcp(&config, action),
                Some(Action::Conversations { action }) => terminal::conversations(&config, action),
                Some(Action::Online { action }) => terminal::online(&config, action),
                Some(Action::Settings) => terminal::settings(&config),
                Some(Action::Bench {
                    sets,
                    first,
                    details,
                }) => bench::run(&config, &sets, first, details),
                Some(Action::Acp { .. } | Action::Page { .. }) => Ok(()),
            })
            .await?
        }
    }
}
