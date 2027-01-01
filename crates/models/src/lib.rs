//! The models: the local ones, where they are, and how they answer; and the online one.

use std::time::Duration;

use local_assistant_core::Stop;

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

/// A stop of the person is seen at this rhythm.
pub const WATCH: Duration = Duration::from_millis(50);

/// Ends with the stop of the person, never before.
pub async fn stopped(stop: &Stop) {
    while !stop.is_stopped() {
        tokio::time::sleep(WATCH).await;
    }
}
