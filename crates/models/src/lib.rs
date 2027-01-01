//! The models: the local ones, where they are, and how they answer; and the online one.

mod cache;
pub mod catalog;
mod chat;
mod llama;
pub mod online;
pub mod store;

pub use cache::CachedMeaning;
pub use catalog::{Catalog, ModelCard, Role};
pub use llama::{Exchange, LlamaMeaning, LlamaRank, LlamaTalk, LoraFile, OnExchange, hardware};
pub use online::OnlineTalk;
pub use store::{Store, digest};
