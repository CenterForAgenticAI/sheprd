//! A reply no prompt asked for: a background task ended and the harness woke
//! the agent to answer it. ACP ends a turn by answering its prompt, and such
//! a reply has none, so the translator says it is over with [`METHOD`] and
//! the session closes it in the transcript as it does a prompt's turn.

use acp::v1 as wire;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::Out;
use crate::rpc::Inbound;

/// The translator's notification that such a reply is complete.
pub(crate) const METHOD: &str = "sheprd/wokenReplyEnded";

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Ended {
    #[serde(default)]
    pub duration_ms: u64,
    pub session_id: String,
    /// Why it stopped; `None` when it failed.
    #[serde(default)]
    pub stop_reason: Option<wire::StopReason>,
    /// What it used, in the shape of a prompt's answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<Value>,
}

pub(crate) fn ended(ended: &Ended) -> Out {
    Out::Session(Inbound::Notification {
        method: METHOD.to_owned(),
        params: serde_json::to_value(ended).unwrap_or(Value::Null),
    })
}
