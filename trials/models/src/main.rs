//! Trial 1: open the three model roles in one Rust program and measure them.
use std::{num::NonZeroU32, path::PathBuf, time::Instant};

use llama_cpp_2::{
    context::params::{LlamaContextParams, LlamaPoolingType},
    llama_backend::LlamaBackend,
    llama_batch::LlamaBatch,
    model::LlamaModel,
};
use serde_json::{Value, json};
use trial_models::{CONTEXT, Outcome, answer, context, open, prompt_of, start};

/// One vector or one score for each text, according to the pooling of the model.
fn pooled(
    backend: &LlamaBackend,
    model: &LlamaModel,
    pooling: LlamaPoolingType,
    texts: &[String],
) -> Outcome<Vec<Vec<f32>>> {
    let params = LlamaContextParams::default()
        .with_n_ctx(NonZeroU32::new(CONTEXT))
        .with_n_batch(CONTEXT)
        .with_n_ubatch(CONTEXT)
        .with_embeddings(true)
        .with_pooling_type(pooling);
    let mut context = model.new_context(backend, params)?;
    let start = Instant::now();
    let mut outputs = Vec::new();
    for text in texts {
        let tokens = model.vocab().tokenize(text.as_bytes(), true, true);
        let mut batch = LlamaBatch::new(tokens.len(), 1);
        batch.add_sequence(&tokens, 0, true)?;
        context.clear_kv_cache();
        context.decode(&mut batch)?;
        outputs.push(context.embeddings_seq_ith(0)?.to_vec());
    }
    println!(
        "  {} texts: {} ms",
        texts.len(),
        start.elapsed().as_millis()
    );
    Ok(outputs)
}

fn cosine(left: &[f32], right: &[f32]) -> f32 {
    let dot: f32 = left.iter().zip(right).map(|(a, b)| a * b).sum();
    let length = |vector: &[f32]| vector.iter().map(|value| value * value).sum::<f32>().sqrt();
    dot / (length(left) * length(right))
}

fn tools() -> Value {
    let text = |about: &str| json!({ "type": "string", "description": about });
    json!([
        { "type": "function", "function": {
            "name": "extend_loan",
            "description": "Extends the loan of a book by a number of days.",
            "parameters": { "type": "object", "required": ["book", "member", "days"], "properties": {
                "book": text("Title of the book"),
                "member": text("Name of the member"),
                "days": { "type": "integer", "description": "Days to add" }
            } }
        } },
        { "type": "function", "function": {
            "name": "find_book",
            "description": "Finds a book by its title or its author.",
            "parameters": { "type": "object", "required": ["query"], "properties": { "query": text("Title or author") } }
        } }
    ])
}

fn main() -> Outcome<()> {
    let folder = PathBuf::from(
        std::env::args()
            .nth(1)
            .ok_or("give the folder of the models")?,
    );
    let backend = start()?;
    let request = "Un membre veut garder son livre plus longtemps";
    let cards = [
        "Prolonger un prêt : repousse la date de retour",
        "Supprimer un livre du catalogue",
        "Inscrire un nouveau membre",
    ];

    let has = |role: &str| {
        std::env::args()
            .nth(2)
            .is_none_or(|roles| roles.contains(role))
    };
    if has("meaning") {
        println!("Meaning");
        let model = open(&backend, &folder.join("embeddinggemma-2-Q8_0.gguf"))?;
        let mut texts = vec![format!("task: search result | query: {request}")];
        texts.extend(
            cards
                .iter()
                .map(|card| format!("title: none | text: {card}")),
        );
        let vectors = pooled(&backend, &model, LlamaPoolingType::Unspecified, &texts)?;
        for (card, vector) in cards.iter().zip(&vectors[1..]) {
            println!("  {:.3} {card}", cosine(&vectors[0], vector));
        }
    }
    if has("ranking") {
        println!("Ranking");
        let model = open(&backend, &folder.join("qwen3-reranker-0.6b-q8_0.gguf"))?;
        let format = model.meta_val_str("tokenizer.chat_template.rerank")?;
        let texts: Vec<_> = cards
            .iter()
            .map(|card| {
                format
                    .replace("{query}", request)
                    .replace("{document}", card)
            })
            .collect();
        for (card, score) in
            cards
                .iter()
                .zip(pooled(&backend, &model, LlamaPoolingType::Rank, &texts)?)
        {
            println!("  {:.4} {card}", score[0]);
        }
    }
    println!("Conversation");
    let model = open(&backend, &folder.join("Qwen3.5-4B-Q4_K_M.gguf"))?;
    let mut context = context(&backend, &model)?;
    for request in [
        "Prolonge de 10 jours le prêt de Dune pour Marie Durand.",
        "Do we have a book by Ursula Le Guin?",
    ] {
        println!("  request: {request}");
        let messages = json!([
            { "role": "system", "content": "You help the staff of a library. Use the tools." },
            { "role": "user", "content": request }
        ]);
        println!(
            "  answer: {}",
            answer(&model, &mut context, &prompt_of(&model, messages, tools())?)?
        );
    }
    Ok(())
}
