//! The part of the assistant that knows neither the models, nor the system, nor the interface.
//!
//! An [`Assistant`] receives a request. It finds the close actions, lets a [`Talk`] model choose,
//! and asks the [`Host`] to approve, to execute and to answer.

pub mod application;
pub mod approval;
pub mod conversation;
pub mod language;
pub mod memory;
pub mod outer;
pub mod roles;
pub mod search;
pub mod settings;
mod shown;
pub mod texts;
mod tools;
pub mod values;
mod words;

pub use application::{
    Action, Application, Danger, Document, Operation, RecordType, VocabularyEntry,
};
pub use approval::{Approval, ApprovalField, ApprovalLine, ApprovalReply};
pub use conversation::{Assistant, AssistantError, Event, Host, Question};
pub use language::Language;
pub use roles::{Meaning, ModelError, Rank, Stop, Talk};
pub use settings::Settings;
pub use shown::shown;
