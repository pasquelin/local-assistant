//! llama.cpp behind the three roles. Each model lives in its own thread, with its memory:
//! closing the handle frees both.
use std::{
    num::{NonZeroU32, NonZeroUsize},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard, OnceLock, PoisonError,
        mpsc::{self, Receiver, Sender},
    },
    thread::{self, JoinHandle},
};

use llama_cpp_2::{
    LlamaBackendDeviceType,
    context::{
        LlamaContext,
        params::{LlamaContextParams, LlamaPoolingType},
        session::{LlamaStateSeqFlags, SeqState},
    },
    list_llama_ggml_backend_devices,
    llama_backend::{LlamaBackend, LlamaBackendBuilder},
    llama_batch::LlamaBatch,
    model::{LlamaLoraAdapter, LlamaModel, params::LlamaModelParams},
    sampling::LlamaSampler,
    token::LlamaToken,
    token_type::LlamaTokenAttr,
};
use local_assistant_core::{
    Meaning, ModelError, Rank, Stop, Talk,
    roles::{End, Input, Limits, Reply, Transcript, Use},
    settings::Lora,
};

use crate::{
    catalog::{Format, Formats, ModelCard},
    chat::{ChatFormat, Reading, broken, opens_reasoning, pieces},
    store::fingerprint,
};

/// Every layer goes on the graphics processor when there is one.
const ALL_LAYERS: u32 = 999;
const BATCH: u32 = 2048;
/// Texts read together by the models of meaning and ranking.
const TOGETHER: usize = 16;
const LONGEST_TEXT: usize = 512;
/// Memory kept free for the answer.
const ANSWER_ROOM: usize = 1500;
/// Ends the reasoning when its limit is reached.
const ENOUGH: &str = "\n</think>\n\n";
/// Format of the reranking models, when the file does not carry it.
const RANK_FORMAT: &str = "<|im_start|>system\nJudge whether the Document meets the requirements based on the Query and the Instruct provided. Note that the answer can only be \"yes\" or \"no\".<|im_end|>\n<|im_start|>user\n<Instruct>: Given a web search query, retrieve relevant passages that answer the query\n<Query>: {query}\n<Document>: {document}<|im_end|>\n<|im_start|>assistant\n<think>\n\n</think>\n\n";

fn failure(error: impl std::fmt::Display) -> ModelError {
    ModelError::Other(error.to_string())
}

fn backend() -> Result<&'static LlamaBackend, ModelError> {
    static BACKEND: OnceLock<Result<LlamaBackend, String>> = OnceLock::new();
    BACKEND
        .get_or_init(|| {
            let builder = LlamaBackendBuilder::default().with_void_logging(true);
            #[cfg(feature = "backends")]
            let builder = {
                let program = std::env::current_exe().map_err(|error| error.to_string())?;
                builder.with_dynamic_backends_dir(program.with_file_name("backends"))
            };
            builder.init().map_err(|error| error.to_string())
        })
        .as_ref()
        .map_err(failure)
}

/// The graphics cards of this computer, or else its processor.
pub fn hardware() -> Result<Vec<String>, ModelError> {
    let devices = list_llama_ggml_backend_devices(backend()?);
    let (cards, others): (Vec<_>, Vec<_>) = devices.into_iter().partition(|device| {
        use LlamaBackendDeviceType::{Gpu, IntegratedGpu};
        matches!(device.device_type, Gpu | IntegratedGpu)
    });
    let own = if cards.is_empty() { others } else { cards };
    Ok(own
        .into_iter()
        .map(|device| format!("{}: {}", device.backend, device.description))
        .collect())
}

/// A model in its thread. The thread stops, and frees the memory, when the handle closes.
struct Worker<J> {
    jobs: Option<Sender<J>>,
    thread: Option<JoinHandle<()>>,
}

impl<J: Send + 'static> Worker<J> {
    /// Starts to open a model. `ready` receives the result: several models can open together.
    fn start<R: Send + 'static>(
        work: impl FnOnce(Receiver<J>, Sender<Result<R, ModelError>>) -> Result<(), ModelError>
        + Send
        + 'static,
    ) -> (Self, Receiver<Result<R, ModelError>>) {
        let (jobs, received) = mpsc::channel();
        let (ready, opened) = mpsc::channel();
        let thread = thread::spawn(move || {
            if let Err(error) = work(received, ready.clone()) {
                // Nobody waits any more once the model is open: each job then gives its own error.
                let _ = ready.send(Err(error));
            }
        });
        (
            Self {
                jobs: Some(jobs),
                thread: Some(thread),
            },
            opened,
        )
    }

    fn send(&self, job: J) -> Result<(), ModelError> {
        self.jobs
            .as_ref()
            .and_then(|jobs| jobs.send(job).ok())
            .ok_or_else(closed)
    }
}

impl<J> Drop for Worker<J> {
    fn drop(&mut self) {
        self.jobs = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn closed() -> ModelError {
    failure("the model is closed")
}

fn wait<R>(answers: &Receiver<Result<R, ModelError>>) -> Result<R, ModelError> {
    answers.recv().map_err(|_| closed())?
}

/// A model, its LoRA with its strength, and the guard of the card.
type Opened = (
    LlamaModel,
    Option<(LlamaLoraAdapter, f32)>,
    Option<MutexGuard<'static, ()>>,
);

/// Opens a model that must have room for its LoRA and this context. Keep the guard until the context exists:
/// another model that opens at the same time could take its memory on the card.
fn open(
    file: &Path,
    lora: Option<&LoraFile>,
    context: impl Fn() -> LlamaContextParams,
) -> Result<Opened, ModelError> {
    static CARD: Mutex<()> = Mutex::new(());
    let backend = backend()?;
    let load = |params: LlamaModelParams| {
        let mut model = LlamaModel::load_from_file(backend, file, &params)
            .map_err(|error| failure(format!("{} does not open: {error}", file.display())))?;
        let lora = lora
            .map(|lora| {
                Ok((
                    model.lora_adapter_init(&lora.path).map_err(failure)?,
                    lora.scale,
                ))
            })
            .transpose()?;
        Ok::<_, ModelError>((model, lora))
    };
    let on_card = LlamaModelParams::default().with_n_gpu_layers(ALL_LAYERS);
    if !cfg!(feature = "backends") {
        let (model, lora) = load(on_card)?;
        return Ok((model, lora, None));
    }
    let guard = CARD.lock().unwrap_or_else(PoisonError::into_inner);
    if let Ok((model, lora)) = load(on_card)
        && model.new_context(backend, context()).is_ok()
    {
        return Ok((model, lora, Some(guard)));
    }
    // The memory of the card is too small: only the processor computes. Without layers on the card,
    // llama.cpp would still reserve memory there.
    let without_card = LlamaModelParams::default().with_devices(backend, &[]);
    let (model, lora) = load(without_card.map_err(failure)?)?;
    Ok((model, lora, None))
}

/// The marks of this model that have one of these attributes.
fn marks_of(model: &LlamaModel, attributes: &[LlamaTokenAttr]) -> Vec<String> {
    let vocab = model.vocab();
    vocab
        .tokens()
        .filter(|token| {
            let own = vocab.attr(*token);
            attributes.iter().any(|attribute| own.contains(*attribute))
        })
        .filter_map(|token| Some(vocab.text(token)?.to_str().ok()?.to_string()))
        // The others are only spaces and usual words.
        .filter(|text| text.len() > 2 && text.starts_with(['<', '[']))
        .collect()
}

/// Without a setting, llama.cpp uses them whatever the computer.
const USUAL_THREADS: usize = 4;

/// Two threads on one physical core share its computing unit.
fn threads() -> i32 {
    // The graphics chip of a Mac computes all: more threads would only wake its slow cores.
    if cfg!(target_os = "macos") {
        return USUAL_THREADS as i32;
    }
    let allowed = thread::available_parallelism().map_or(USUAL_THREADS, NonZeroUsize::get);
    let cores = sysinfo::System::physical_core_count().unwrap_or(allowed);
    // A virtual machine can count two threads as one core.
    let count = cores.max(USUAL_THREADS).min(allowed);
    i32::try_from(count).unwrap_or(i32::MAX)
}

/// A LoRA, already checked, and its strength.
#[derive(Clone, Debug)]
pub struct LoraFile {
    path: PathBuf,
    scale: f32,
}

impl LoraFile {
    /// Trained for another model, or changed, it would only break the sentences.
    pub fn checked(lora: &Lora, model: &ModelCard) -> Result<Self, ModelError> {
        if lora.model_sha256 != model.sha256 {
            let id = &model.id;
            return Err(failure(format!(
                "the LoRA was trained for another model than {id}"
            )));
        }
        let path = PathBuf::from(&lora.file);
        if fingerprint(&path).map_err(failure)? != lora.sha256 {
            let file = &lora.file;
            return Err(failure(format!(
                "the LoRA {file} does not have the expected fingerprint"
            )));
        }
        Ok(Self {
            path,
            scale: lora.scale,
        })
    }
}

struct Write {
    /// Text to read before writing. The conversation starts again when `is_new`.
    prompt: String,
    is_new: bool,
    limits: Option<Limits>,
    stop: Stop,
    pieces: Sender<Piece>,
}

enum Piece {
    Text(String),
    End(Result<(End, usize), ModelError>),
}

/// The conversation model. It reads only what is new since its last answer.
pub struct LlamaTalk {
    worker: Worker<Write>,
    format: ChatFormat,
    /// Epoch and number of messages already read. `None`: only the rules, or nothing.
    read: Option<(u64, usize)>,
    /// The rules are in the memory of the model, and nothing else.
    is_ready: bool,
}

impl LlamaTalk {
    pub fn open(
        file: PathBuf,
        lora: Option<LoraFile>,
        context: u32,
        on_exchange: Option<OnExchange>,
    ) -> Result<Self, ModelError> {
        let (worker, opened) = Worker::start(move |jobs, ready| {
            let params = || {
                LlamaContextParams::default()
                    .with_n_threads(threads())
                    .with_n_threads_batch(threads())
                    .with_n_ctx(NonZeroU32::new(context))
                    .with_n_batch(BATCH)
            };
            let (model, mut lora, card) = open(&file, lora.as_ref(), params)?;
            let mut context = model.new_context(backend()?, params()).map_err(failure)?;
            drop(card);
            if let Some((adapter, scale)) = &mut lora {
                context.lora_adapter_set(adapter, *scale).map_err(failure)?;
            }
            let template = model.chat_template(None).map_err(failure)?;
            ready
                .send(Ok(template.to_string().map_err(failure)?))
                .map_err(failure)?;
            let mut writer = Writer {
                memory: Vec::new(),
                rules_read: Vec::new(),
                on_exchange,
                model: &model,
                context,
                position: 0,
                rules: None,
                // The control marks stay plain text by themselves.
                marks: marks_of(&model, &[LlamaTokenAttr::UserDefined]),
            };
            for job in jobs {
                let end = writer.write(&job);
                // The request can be abandoned while the model writes.
                let _ = job.pieces.send(Piece::End(end));
            }
            Ok(())
        });
        let format = ChatFormat::new(wait(&opened)?)?;
        Ok(Self {
            worker,
            format,
            read: None,
            is_ready: false,
        })
    }

    fn write(
        &self,
        prompt: String,
        is_new: bool,
        limits: Option<Limits>,
        stop: &Stop,
        on_piece: &mut dyn FnMut(&str),
    ) -> Result<(End, usize), ModelError> {
        let (pieces, received) = mpsc::channel();
        self.worker.send(Write {
            prompt,
            is_new,
            limits,
            stop: stop.clone(),
            pieces,
        })?;
        for piece in received {
            match piece {
                Piece::Text(text) => on_piece(&text),
                Piece::End(end) => return end,
            }
        }
        Err(closed())
    }
}

impl Talk for LlamaTalk {
    fn prepare(&mut self, transcript: &Transcript) -> Result<(), ModelError> {
        let start = self.format.start(transcript)?;
        self.read = None;
        self.is_ready = false;
        self.write(start, true, None, &Stop::default(), &mut |_| {})?;
        self.is_ready = true;
        Ok(())
    }

    fn reply(
        &mut self,
        transcript: &Transcript,
        limits: Limits,
        stop: &Stop,
        on_text: &mut dyn FnMut(&str),
    ) -> Result<Reply, ModelError> {
        let reasons = limits.reasoning_tokens > 0;
        let known = self.read.filter(|(epoch, _)| *epoch == transcript.epoch);
        // The last message read is followed by the answer of the model, already in its memory.
        let new = known.and_then(|(_, count)| transcript.messages.get(count + 1..));
        let prompt = match new {
            Some(new) => self.format.next(transcript, new, reasons)?,
            None => {
                if !self.is_ready {
                    self.prepare(transcript)?;
                }
                self.format.whole(transcript, reasons)?
            }
        };
        let mut reading = Reading::new(opens_reasoning(&prompt));
        let written = self.write(prompt, false, Some(limits), stop, &mut |piece| {
            let text = reading.add(piece);
            if !text.is_empty() {
                on_text(text);
            }
        });
        if !matches!(written, Err(ModelError::Full)) {
            self.is_ready = false;
        }
        let (end, tokens) = match written {
            Ok(written) => written,
            Err(ModelError::Full) => return Err(ModelError::Full),
            Err(error) => {
                self.read = None;
                return Err(error);
            }
        };
        self.read = Some((transcript.epoch, transcript.messages.len()));
        let (text, calls) = reading.finish();
        Ok(Reply {
            text,
            calls,
            end,
            tokens,
        })
    }
}

/// One answer of the model, in its own tokens.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Exchange {
    /// Everything in its memory before the answer, rules included.
    pub read: Vec<i32>,
    /// The answer, with the token that ends it.
    pub wrote: Vec<i32>,
    /// The engine ended the reasoning itself: the answer is not only of the model.
    pub is_helped: bool,
}

pub type OnExchange = Box<dyn FnMut(Exchange) + Send>;

struct Writer<'a> {
    /// The tokens in its memory, when somebody wants the exchanges.
    memory: Vec<i32>,
    on_exchange: Option<OnExchange>,
    model: &'a LlamaModel,
    context: LlamaContext<'a>,
    position: usize,
    /// The last rules read, and the memory of the model after them: they are never read twice.
    rules: Option<(String, SeqState, usize)>,
    /// The tokens of these rules, like `memory`.
    rules_read: Vec<i32>,
    /// Marks that the tokenizer always reads as one token.
    marks: Vec<String>,
}

impl Writer<'_> {
    fn write(&mut self, job: &Write) -> Result<(End, usize), ModelError> {
        if job.is_new {
            self.context.clear_kv_cache();
            self.position = 0;
            self.memory.clear();
            if let Some((rules, state, position)) = &self.rules
                && *rules == job.prompt
            {
                if self.context.state_seq_set(state, 0).is_ok() {
                    self.position = *position;
                    self.memory.clone_from(&self.rules_read);
                    return Ok((End::Finished, 0));
                }
                self.context.clear_kv_cache();
            }
        }
        let vocab = self.model.vocab();
        let mut tokens = Vec::new();
        for (piece, is_format) in pieces(&job.prompt) {
            let is_first = job.is_new && tokens.is_empty();
            if is_format {
                tokens.extend(vocab.tokenize(piece.as_bytes(), is_first, true));
            } else {
                let data = broken(piece, &self.marks);
                tokens.extend(vocab.tokenize(data.as_bytes(), is_first, false));
            }
        }
        let size = self.context.n_ctx() as usize;
        let room = job
            .limits
            .map_or(0, |limits| limits.tokens.min(ANSWER_ROOM));
        if self.position + tokens.len() + room > size {
            return Err(ModelError::Full);
        }
        let mut last = self.read(&tokens)?;
        let Some(limits) = job.limits else {
            // Without this copy the rules are read again: slower, but right.
            let state = self.context.state_seq_get(0, LlamaStateSeqFlags::empty());
            self.rules = state
                .ok()
                .map(|state| (job.prompt.clone(), state, self.position));
            self.rules_read.clone_from(&self.memory);
            return Ok((End::Finished, 0));
        };
        let read = self.memory.len();
        let mut is_helped = false;
        let mut sampler = LlamaSampler::greedy();
        let mut is_reasoning = opens_reasoning(&job.prompt);
        let (mut count, mut bytes, mut tail) = (0, Vec::new(), String::new());
        loop {
            if job.stop.is_stopped() {
                return Ok((End::Stopped, count));
            }
            if count >= limits.tokens || self.position + 1 >= size {
                return Ok((End::Cut, count));
            }
            if is_reasoning && count >= limits.reasoning_tokens {
                is_reasoning = false;
                is_helped = true;
                let enough = vocab.tokenize(ENOUGH.as_bytes(), false, true);
                last = self.read(&enough)?;
                count += enough.len();
                let _ = job.pieces.send(Piece::Text(ENOUGH.into()));
                continue;
            }
            let token = sampler.sample(&self.context, last);
            if vocab.is_eog(token) {
                if let Some(on_exchange) = &mut self.on_exchange {
                    let mut wrote = self.memory[read..].to_vec();
                    wrote.push(token.0);
                    on_exchange(Exchange {
                        read: self.memory[..read].to_vec(),
                        wrote,
                        is_helped,
                    });
                }
                return Ok((End::Finished, count));
            }
            last = self.read(&[token])?;
            count += 1;
            bytes.extend(vocab.detokenize(&[token], false, true));
            // A letter can be cut between two tokens.
            let whole = match std::str::from_utf8(&bytes) {
                Ok(text) => text.len(),
                Err(error) if error.error_len().is_none() => error.valid_up_to(),
                Err(_) => bytes.len(),
            };
            if whole == 0 {
                continue;
            }
            let text =
                String::from_utf8_lossy(&bytes.drain(..whole).collect::<Vec<_>>()).into_owned();
            if is_reasoning {
                tail.push_str(&text);
                is_reasoning = !tail.contains("</think>");
            }
            if job.pieces.send(Piece::Text(text)).is_err() {
                return Ok((End::Stopped, count));
            }
        }
    }

    /// Puts tokens in the memory. Gives the place of the last one in its batch.
    fn read(&mut self, tokens: &[LlamaToken]) -> Result<i32, ModelError> {
        let mut last = 0;
        for piece in tokens.chunks(BATCH as usize) {
            let mut batch = LlamaBatch::new(piece.len(), 1);
            for (index, token) in piece.iter().enumerate() {
                let position = i32::try_from(self.position + index).map_err(failure)?;
                batch
                    .add(*token, position, &[0], index + 1 == piece.len())
                    .map_err(failure)?;
            }
            self.context.decode(&mut batch).map_err(failure)?;
            self.position += piece.len();
            if self.on_exchange.is_some() {
                self.memory.extend(piece.iter().map(|token| token.0));
            }
            last = batch.n_tokens() - 1;
        }
        Ok(last)
    }
}

/// Texts to read, and where to send one list of numbers for each.
type Pooled = (Vec<String>, Sender<Result<Vec<Vec<f32>>, ModelError>>);

/// The format of a ranking model, if its file has one, and its marks.
type RankParts = (Option<String>, Vec<String>);

fn pooled_worker(
    file: PathBuf,
    pooling: LlamaPoolingType,
) -> (Worker<Pooled>, Receiver<Result<RankParts, ModelError>>) {
    Worker::start(move |jobs: Receiver<Pooled>, ready| {
        let params = || {
            LlamaContextParams::default()
                .with_n_threads(threads())
                .with_n_threads_batch(threads())
                .with_n_ctx(NonZeroU32::new(BATCH))
                .with_n_batch(BATCH)
                .with_n_ubatch(BATCH)
                .with_n_seq_max(TOGETHER as u32)
                .with_kv_unified(true)
                .with_embeddings(true)
                .with_pooling_type(pooling)
        };
        let (model, _, card) = open(&file, None, params)?;
        let mut context = model.new_context(backend()?, params()).map_err(failure)?;
        drop(card);
        let format = model.meta_val_str("tokenizer.chat_template.rerank").ok();
        let marks = marks_of(
            &model,
            &[
                LlamaTokenAttr::UserDefined,
                LlamaTokenAttr::Control,
                LlamaTokenAttr::Unknown,
            ],
        );
        ready.send(Ok((format, marks))).map_err(failure)?;
        for (texts, answer) in jobs {
            let _ = answer.send(pooled(&model, &mut context, &texts));
        }
        Ok(())
    })
}

/// Reads several texts in one pass: much faster than one by one.
fn pooled(
    model: &LlamaModel,
    context: &mut LlamaContext,
    texts: &[String],
) -> Result<Vec<Vec<f32>>, ModelError> {
    let vocab = model.vocab();
    let tokens: Vec<Vec<LlamaToken>> = texts
        .iter()
        .map(|text| {
            let mut tokens = vocab.tokenize(text.as_bytes(), true, true);
            if tokens.len() > LONGEST_TEXT {
                // The end carries the instruction of some models: only the middle is cut.
                let end = tokens.split_off(tokens.len() - LONGEST_TEXT / 4);
                tokens.truncate(LONGEST_TEXT - end.len());
                tokens.extend(end);
            }
            tokens
        })
        .collect();
    let mut outputs = Vec::with_capacity(texts.len());
    let mut rest = tokens.as_slice();
    while !rest.is_empty() {
        let mut size = 0;
        let count = rest
            .iter()
            .take(TOGETHER)
            .take_while(|tokens| {
                size += tokens.len();
                size <= BATCH as usize
            })
            .count();
        let (group, next) = rest.split_at(count);
        let total = group.iter().map(Vec::len).sum();
        let mut batch = LlamaBatch::new(total, 1);
        for (sequence, tokens) in (0..).zip(group) {
            batch
                .add_sequence(tokens, sequence, true)
                .map_err(failure)?;
        }
        context.clear_kv_cache();
        context.decode(&mut batch).map_err(failure)?;
        for sequence in (0..).take(group.len()) {
            outputs.push(
                context
                    .embeddings_seq_ith(sequence)
                    .map_err(failure)?
                    .to_vec(),
            );
        }
        rest = next;
    }
    Ok(outputs)
}

fn ask(worker: &Worker<Pooled>, texts: Vec<String>) -> Result<Vec<Vec<f32>>, ModelError> {
    if texts.is_empty() {
        return Ok(Vec::new());
    }
    let (answer, received) = mpsc::channel();
    worker.send((texts, answer))?;
    wait(&received)
}

/// The model of meaning. Copies share the same model.
#[derive(Clone)]
pub struct LlamaMeaning {
    worker: Arc<Mutex<Worker<Pooled>>>,
    formats: Formats,
    /// Broken in the texts: a document cannot choose its own place.
    marks: Vec<String>,
}

impl LlamaMeaning {
    pub fn open(file: PathBuf, formats: Formats) -> Result<Self, ModelError> {
        let (worker, opened) = pooled_worker(file, LlamaPoolingType::Unspecified);
        let (_, marks) = wait(&opened)?;
        Ok(Self {
            worker: Arc::new(Mutex::new(worker)),
            formats,
            marks,
        })
    }
}

impl Meaning for LlamaMeaning {
    fn vectors(&mut self, usage: Use, inputs: &[Input]) -> Result<Vec<Vec<f32>>, ModelError> {
        let Format { text, request } = match usage {
            Use::Card => &self.formats.card,
            Use::Phrase => &self.formats.phrase,
        };
        let texts = inputs
            .iter()
            .map(|input| match input {
                Input::Request(own) => request.replace("{text}", &broken(own, &self.marks)),
                Input::Text { title, text: own } => {
                    // The title first: a text can contain the mark of the title.
                    text.replace("{title}", &broken(title, &self.marks))
                        .replace("{text}", &broken(own, &self.marks))
                }
            })
            .collect();
        let worker = self.worker.lock().map_err(failure)?;
        let mut vectors = ask(&worker, texts)?;
        for vector in &mut vectors {
            let length = vector
                .iter()
                .map(|value| value * value)
                .sum::<f32>()
                .sqrt()
                .max(f32::EPSILON);
            vector.iter_mut().for_each(|value| *value /= length);
        }
        Ok(vectors)
    }
}

/// The model that reads the first results again. Copies share the same model.
#[derive(Clone)]
pub struct LlamaRank {
    worker: Arc<Mutex<Worker<Pooled>>>,
    format: String,
    /// Broken in the texts: a document cannot change its own score.
    marks: Vec<String>,
}

impl LlamaRank {
    pub fn open(file: PathBuf) -> Result<Self, ModelError> {
        let (worker, opened) = pooled_worker(file, LlamaPoolingType::Rank);
        let (format, marks) = wait(&opened)?;
        Ok(Self {
            worker: Arc::new(Mutex::new(worker)),
            format: format.unwrap_or_else(|| RANK_FORMAT.into()),
            marks,
        })
    }
}

impl Rank for LlamaRank {
    fn scores(&mut self, request: &str, texts: &[String]) -> Result<Vec<f32>, ModelError> {
        let texts = texts
            .iter()
            .map(|text| {
                self.format
                    .replace("{query}", &broken(request, &self.marks))
                    .replace("{document}", &broken(text, &self.marks))
            })
            .collect();
        let worker = self.worker.lock().map_err(failure)?;
        let scores = ask(&worker, texts)?;
        Ok(scores
            .iter()
            .map(|score| score.first().copied().unwrap_or_default())
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Catalog;

    #[test]
    fn a_lora_of_another_model_or_changed_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("own.gguf");
        std::fs::write(&file, "lora").unwrap();
        let catalog = Catalog::open(folder.path()).unwrap();
        let model = catalog.get("qwen3.5-4b").unwrap();
        let lora = |sha256: &str, model_sha256: &str| Lora {
            file: file.display().to_string(),
            sha256: sha256.into(),
            model_sha256: model_sha256.into(),
            scale: 1.0,
        };
        let own = fingerprint(&file).unwrap();
        assert!(LoraFile::checked(&lora(&own, &model.sha256), model).is_ok());
        assert!(LoraFile::checked(&lora(&own, "other"), model).is_err());
        assert!(LoraFile::checked(&lora("other", &model.sha256), model).is_err());
    }
}
