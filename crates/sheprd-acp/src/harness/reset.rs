//! A harness that starts its conversation over in place, as Claude Code
//! does on `/clear`, often under a new session id. The translator reports
//! [`METHOD`] once it knows that id, so the session marks the transcript,
//! forgets what it told the agent, and continues the new session, not the
//! discarded one, when the chat is resumed.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::Out;
use crate::rpc::Inbound;

/// The translator's notification: the agent no longer sees the
/// conversation so far.
pub(crate) const METHOD: &str = "herdr/conversation_reset";

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Reset {
    /// The session the agent held until now.
    pub session_id: String,
    /// The session the agent continues in, when it started another.
    #[serde(default)]
    pub new_session_id: Option<String>,
}

/// Tells the session that the agent of `session` started over, in `new`
/// when it opened another session.
pub(crate) fn reset(session: &str, new: Option<&str>) -> Out {
    let params = Reset {
        session_id: session.to_owned(),
        new_session_id: new.map(str::to_owned),
    };
    Out::Session(Inbound::Notification {
        method: METHOD.to_owned(),
        params: serde_json::to_value(params).unwrap_or(Value::Null),
    })
}
