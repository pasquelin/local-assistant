//! The assistant of the fictional library, with the Rust SDK.
//! The SDK gives no interface: this example asks in the terminal, a window would show a card.
use std::{
    env,
    io::{Write, stdout},
    sync::{Arc, Mutex, PoisonError},
};

use local_assistant_library::Library;
use local_assistant_sdk::{
    Application, Approval, Error, Event, Host, LocalAssistant, Model, Options, Progress, Question,
    Values,
};
use serde_json::Value;
use tokio::{
    io::{AsyncBufReadExt, BufReader, Lines, Stdin, stdin},
    sync::Mutex as AsyncMutex,
};

/// The next line of the person. `None` at the end of the input.
struct Person(AsyncMutex<Lines<BufReader<Stdin>>>);

impl Person {
    async fn answer(&self, question: &str) -> Option<String> {
        print!("{question} ");
        let _ = stdout().flush();
        self.0.lock().await.next_line().await.ok().flatten()
    }

    async fn agrees(&self, question: &str) -> bool {
        let answer = self.answer(&format!("{question} (yes/no)")).await;
        answer.is_some_and(|own| own.trim().eq_ignore_ascii_case("yes"))
    }
}

struct Desk {
    library: Mutex<Library>,
    person: Arc<Person>,
}

impl Host for Desk {
    async fn run(&self, action: String, values: Values) -> Result<Value, String> {
        let mut library = self.library.lock().unwrap_or_else(PoisonError::into_inner);
        library.run(&action, &values).map(Value::String)
    }

    async fn approve(&self, approval: Approval) -> Option<Values> {
        println!("\n{} {}", approval.action, approval.effect);
        for line in &approval.lines {
            println!("  {}: {}", line.label, line.value);
        }
        let mut values = Values::new();
        for field in approval.fields {
            println!("  {}: {}", field.label, field.value);
            values.insert(field.name, field.value);
        }
        self.person.agrees("Accept?").await.then_some(values)
    }

    async fn ask(&self, questions: Vec<Question>) -> Option<Vec<Vec<String>>> {
        let mut answers = Vec::new();
        for own in questions {
            println!("\n{}", own.question);
            for choice in &own.choices {
                println!("  - {choice}");
            }
            let help = if own.is_multiple {
                "Your answers, with a comma between them:"
            } else {
                "Your answer:"
            };
            let answer = self.person.answer(help).await?;
            answers.push(if own.is_multiple {
                answer.split(',').map(|own| own.trim().into()).collect()
            } else {
                vec![answer]
            });
        }
        Some(answers)
    }

    fn event(&self, event: Event) {
        match event {
            Event::Text { text } => print!("{text}"),
            Event::NotKept { reason } => println!("(not kept: {reason})"),
            Event::Person { text } => println!("> {text}"),
            Event::Started { title, .. } => println!("… {title}"),
            Event::Ended { is_done, .. } if !is_done => println!("  not done"),
            Event::Ended { .. } => {}
            Event::Forgotten { count } => println!("({count} old messages are forgotten)"),
            Event::Online { address, model } => println!("(online model: {model}, {address})"),
        }
        let _ = stdout().flush();
    }

    fn progress(&self, progress: Progress) {
        let percent = progress.present * 100 / progress.bytes.max(1);
        print!("\r{}: {percent} %", progress.id);
        let _ = stdout().flush();
    }
}

/// Nothing is downloaded without a yes.
async fn download(
    assistant: &LocalAssistant<Desk>,
    person: &Person,
    models: Vec<Model>,
) -> anyhow::Result<bool> {
    for model in models {
        let megabytes = model.bytes / 1_000_000;
        let question = format!(
            "Download {} ({megabytes} MB, licence {})?",
            model.name, model.license
        );
        if !person.agrees(&question).await {
            return Ok(false);
        }
        assistant.download_model(&model.id).await?;
        println!();
    }
    Ok(true)
}

async fn talk(assistant: &LocalAssistant<Desk>, person: &Person) -> anyhow::Result<()> {
    println!("The models open…");
    if let Err(error) = assistant.open().await {
        let Error::MissingModels(models) = error else {
            return Err(error.into());
        };
        if !download(assistant, person, models).await? {
            return Ok(());
        }
        assistant.open().await?;
    }
    while let Some(request) = person.answer("\n>").await {
        if !request.trim().is_empty() {
            match assistant.ask(&request).await {
                Err(Error::Closed) => return Err(Error::Closed.into()),
                Err(error) => println!("{error}"),
                Ok(_) => println!(),
            }
        }
    }
    Ok(())
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let application: Application =
        serde_json::from_str(include_str!("../../library/application.json"))?;
    let options = Options {
        program: env::var_os("LOCAL_ASSISTANT")
            .unwrap_or_else(|| "target/release/local-assistant".into())
            .into(),
        application,
        settings: match env::var("SETTINGS") {
            Ok(settings) => Some(serde_json::from_str(&settings)?),
            Err(_) => None,
        },
        ..Options::default()
    };
    let person = Arc::new(Person(AsyncMutex::new(BufReader::new(stdin()).lines())));
    let desk = Desk {
        library: Mutex::new(Library::new()?),
        person: person.clone(),
    };
    let assistant = LocalAssistant::start(options, desk).await?;
    let end = talk(&assistant, &person).await;
    assistant.close().await;
    end
}
