//! The local models: which ones exist, where they are, and how they answer.

mod cache;
pub mod catalog;
mod chat;
mod llama;
pub mod store;

pub use cache::CachedMeaning;
pub use catalog::{Catalog, ModelCard, Role};
pub use llama::{LlamaMeaning, LlamaRank, LlamaTalk, LoraFile};
pub use store::Store;
