//! The models: the local ones, where they are, and how they answer; and the online one.

mod cache;
pub mod catalog;
mod chat;
mod llama;
pub mod online;
pub mod store;

pub use cache::CachedMeaning;
pub use catalog::{Catalog, ModelCard, Role};
pub use llama::{LlamaMeaning, LlamaRank, LlamaTalk, LoraFile, computes_on};
pub use online::OnlineTalk;
pub use store::{Store, digest};
