//! What a delegated chat tells the chat that started it, so an orchestrating
//! agent hears from its workers instead of polling them.

use serde::{Deserialize, Deserializer, Serialize};

use crate::{Agent, proof::Proof};

/// The most of a worker's words a report carries, in characters.
pub const MAX_WORKER_TEXT: usize = 3_000;

/// Why a worker reports.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkerState {
    /// Its turn ended and nothing it started still runs.
    Finished,
    /// It waits for an answer only the person can give.
    Asking,
    /// Its turn or its agent failed.
    Failed,
    /// The person stopped it.
    Stopped,
}

/// One report, sent over the parent's local attach socket.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct WorkerReport {
    pub state: WorkerState,
    /// The first line of the brief the worker was started with.
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<Agent>,
    /// The pane it runs in, for the parent's `--pane`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pane: Option<String>,
    /// What its checks prove, once it finished. Left out by older programs.
    #[serde(
        default,
        deserialize_with = "known_proof",
        skip_serializing_if = "Option::is_none"
    )]
    pub proof: Option<Proof>,
    /// Background commands it left running.
    #[serde(default)]
    pub running: usize,
    /// Its last reply, its question, or the error.
    pub text: String,
}

/// The proof, or `None` for one of a newer program that names checks this one
/// does not know: the report still counts without it.
fn known_proof<'de, D: Deserializer<'de>>(from: D) -> Result<Option<Proof>, D::Error> {
    let value = serde_json::Value::deserialize(from)?;
    Ok(serde_json::from_value(value).ok())
}

#[cfg(test)]
mod tests;
