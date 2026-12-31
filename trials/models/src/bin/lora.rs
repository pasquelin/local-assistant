//! Trial 3: the same questions, without then with a LoRA trained elsewhere.
use std::path::Path;

use serde_json::{Value, json};
use trial_models::{Outcome, answer, context, open, prompt_of, start};

fn main() -> Outcome<()> {
    let files: Vec<String> = std::env::args().skip(1).collect();
    let [base, lora, questions @ ..] = files.as_slice() else {
        return Err("give the model, the LoRA, then the questions".into());
    };
    let backend = start()?;
    let mut model = open(&backend, Path::new(base))?;
    let mut adapter = model.lora_adapter_init(lora)?;
    for with_lora in [false, true] {
        let mut context = context(&backend, &model)?;
        if with_lora {
            context.lora_adapter_set(&mut adapter, 1.0)?;
        }
        println!("{} LoRA", if with_lora { "With" } else { "Without" });
        for question in questions {
            let messages = json!([{ "role": "user", "content": question }]);
            println!("  request: {question}");
            println!(
                "  answer: {}",
                answer(
                    &model,
                    &mut context,
                    &prompt_of(&model, messages, Value::Null)?
                )?
            );
        }
    }
    Ok(())
}
