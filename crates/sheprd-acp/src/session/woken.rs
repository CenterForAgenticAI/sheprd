//! Replies the agent gives with no prompt running, woken by a background
//! task. Each ends in the transcript with the line a prompt's turn ends
//! with, so every client says when it came and how long it took.

use acp::v1 as wire;
use serde_json::Value;
use sheprd_chat_protocol::{Author, EntryKind, TurnEnd, TurnSummary};

use super::{Session, Update, now_ms};
use crate::{harness::woken::Ended, project};

pub(super) fn turn_end(reason: wire::StopReason) -> TurnEnd {
    match reason {
        wire::StopReason::EndTurn => TurnEnd::Done,
        wire::StopReason::Cancelled => TurnEnd::Cancelled,
        wire::StopReason::MaxTokens | wire::StopReason::MaxTurnRequests => TurnEnd::Limit,
        wire::StopReason::Refusal => TurnEnd::Refused,
        _ => TurnEnd::Other,
    }
}

impl<R: FnMut(Update)> Session<R> {
    pub(super) fn woken_reply_ended(&mut self, params: Value) {
        let tokens = project::tokens(&params);
        let Ok(ended) = serde_json::from_value::<Ended>(params) else {
            return;
        };
        let ours = self
            .acp_session
            .as_ref()
            .is_some_and(|ours| *ours.0 == *ended.session_id);
        if !ours || self.turn.is_some() || self.loading.is_some() {
            return;
        }
        self.end_agent_text();
        if !self.has_open_reply() {
            return;
        }
        let summary = self.projector.turn(TurnSummary {
            model: self.transcript.model_label(),
            duration_ms: ended.duration_ms,
            end: ended.stop_reason.map_or(TurnEnd::Failed, turn_end),
            ended_ms: Some(now_ms()),
            patch: None,
            tokens,
        });
        self.emit(summary);
        self.keep_entries();
    }

    /// Whether the agent said or showed something since the last turn ended. Not when
    /// the person stopped that turn: its end stays the latest one, which is
    /// what tells that they did.
    fn has_open_reply(&self) -> bool {
        let mut said = false;
        for entry in self.transcript.entries.iter().rev() {
            match &entry.kind {
                EntryKind::Agent { .. }
                | EntryKind::Image {
                    author: Author::Agent,
                    ..
                } => said = true,
                EntryKind::Turn(turn) => return said && turn.end != TurnEnd::Cancelled,
                EntryKind::User { .. } => return said,
                _ => {}
            }
        }
        said
    }
}
