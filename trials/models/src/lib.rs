//! What the trials share: open a model, write its conversation format, let it answer.
use std::{error::Error, num::NonZeroU32, path::Path, time::Instant};

use llama_cpp_2::{
    context::{LlamaContext, params::LlamaContextParams},
    llama_backend::{LlamaBackend, LlamaBackendBuilder},
    llama_batch::LlamaBatch,
    model::{LlamaModel, params::LlamaModelParams},
    sampling::LlamaSampler,
};
use serde_json::{Value, json};

pub type Outcome<T> = Result<T, Box<dyn Error>>;

pub const CONTEXT: u32 = 4096;
const MOST_TOKENS: usize = 300;

/// Opens llama.cpp. Its own messages appear only if the variable LOGS exists.
pub fn start() -> Outcome<LlamaBackend> {
    let is_silent = std::env::var_os("LOGS").is_none();
    Ok(LlamaBackendBuilder::default()
        .with_void_logging(is_silent)
        .with_stderr_logging(true)
        .init()?)
}

pub fn open(backend: &LlamaBackend, file: &Path) -> Outcome<LlamaModel> {
    let start = Instant::now();
    let params = LlamaModelParams::default().with_n_gpu_layers(999);
    let model = LlamaModel::load_from_file(backend, file, &params)?;
    println!("  open: {} ms", start.elapsed().as_millis());
    Ok(model)
}

pub fn context<'a>(backend: &LlamaBackend, model: &'a LlamaModel) -> Outcome<LlamaContext<'a>> {
    let params = LlamaContextParams::default()
        .with_n_ctx(NonZeroU32::new(CONTEXT))
        .with_n_batch(CONTEXT);
    Ok(model.new_context(backend, params)?)
}

/// The model file carries its own conversation format: no format is written here.
pub fn prompt_of(model: &LlamaModel, messages: Value, tools: Value) -> Outcome<String> {
    let source = model.chat_template(None)?.to_string()?;
    let mut environment = minijinja::Environment::new();
    environment.set_unknown_method_callback(minijinja_contrib::pycompat::unknown_method_callback);
    environment.add_function(
        "raise_exception",
        |text: String| -> Result<String, minijinja::Error> {
            Err(minijinja::Error::new(
                minijinja::ErrorKind::InvalidOperation,
                text,
            ))
        },
    );
    environment.add_template("chat", &source)?;
    Ok(environment.get_template("chat")?.render(json!({
        "messages": messages,
        "tools": tools,
        "add_generation_prompt": true,
        "enable_thinking": false
    }))?)
}

pub fn answer(model: &LlamaModel, context: &mut LlamaContext, prompt: &str) -> Outcome<String> {
    let vocab = model.vocab();
    let tokens = vocab.tokenize(prompt.as_bytes(), true, true);
    let mut batch = LlamaBatch::new(CONTEXT as usize, 1);
    batch.add_sequence(&tokens, 0, false)?;
    context.clear_kv_cache();
    let start = Instant::now();
    context.decode(&mut batch)?;
    let mut sampler = LlamaSampler::greedy();
    let mut token = sampler.sample(context, batch.n_tokens() - 1);
    let read = start.elapsed().as_secs_f32();
    let start = Instant::now();
    let mut written = Vec::new();
    while !vocab.is_eog(token) && written.len() < MOST_TOKENS {
        let position = i32::try_from(tokens.len() + written.len())?;
        written.push(token);
        batch.clear();
        batch.add(token, position, &[0], true)?;
        context.decode(&mut batch)?;
        token = sampler.sample(context, 0);
    }
    let speed = |count: usize, seconds: f32| count as f32 / seconds;
    println!(
        "  read {} tokens at {:.0} per second, wrote {} at {:.0} per second",
        tokens.len(),
        speed(tokens.len(), read),
        written.len(),
        speed(written.len(), start.elapsed().as_secs_f32())
    );
    Ok(
        String::from_utf8_lossy(&vocab.detokenize(&written, false, true))
            .trim()
            .to_string(),
    )
}
