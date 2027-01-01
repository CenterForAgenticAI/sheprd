//! Live chat notification decisions powered by the shared trigger engine in
//! `sheprd-remote-control::push`, so desktop hears the exact same PR watch
//! updates, finished verdicts, questions, errors, `::wizz` calls, and
//! permission clears as mobile push.

use sheprd_chat_protocol::{Change, PermissionId, Transcript};
use sheprd_remote_control::push::{Chat, Notification, Privacy, TurnPull, decide};
use std::collections::VecDeque;
use uuid::Uuid;

/// Bounded per-session queue of unread notification decisions.
const MAX_PENDING: usize = 32;

/// One decision emitted by a live or catch-up chat `Change`.
#[derive(Clone, Debug)]
pub(crate) enum Event {
    Notify(Box<Notification>),
    /// Clears only the banner/card matching `(epoch, permission)` so a
    /// reconnecting window replaying an older resolution never hides a newer
    /// pending approval shown by another window.
    ClearPermission {
        epoch: Uuid,
        permission: PermissionId,
    },
}

/// Identifying labels for a chat session, refreshed by the window as workspace
/// and tab metadata arrive.
#[derive(Clone, Debug, Default)]
pub(crate) struct Context {
    pub(crate) pane: String,
    pub(crate) title: String,
    pub(crate) workspace: String,
}

/// Tracks running-turn PR touches and buffers live notification decisions
/// emitted by `ServerMessage::Change` frames (never snapshots/replays).
#[derive(Debug, Default)]
pub(super) struct Tracker {
    context: Context,
    turn_pull: TurnPull,
    pending: VecDeque<Event>,
}

impl Tracker {
    pub(super) fn set_context(&mut self, pane: String, title: String, workspace: String) {
        self.context.pane = pane;
        self.context.title = title;
        self.context.workspace = workspace;
    }

    pub(super) fn carried(&mut self, before: &Transcript, after: &Transcript) {
        let current = std::mem::take(&mut self.turn_pull);
        self.turn_pull = current.carried(before, after);
    }

    /// Evaluates one `change` against the transcript `before` applying it.
    /// Always steps `TurnPull` so running-turn PR state stays accurate across
    /// reconnect catch-up, while emitting new notifications only once `live` is
    /// true (`CatchUp::Current`). Silent clears (`PermissionResolved`) carry
    /// their exact `(epoch, permission)` identity so they pass through during
    /// catch-up without hiding a newer approval shown in another window.
    pub(super) fn observe(
        &mut self,
        agent: &str,
        before: &Transcript,
        change: &Change,
        epoch: Uuid,
        live: bool,
    ) {
        let pr = self.turn_pull.step(change);
        // Every PermissionResolved emits a scoped clear (matched by exact
        // `(epoch, permission_id)`), so answering concurrent approvals in any
        // order dismisses whichever banner matches without affecting others.
        if let Change::PermissionResolved { id } = change {
            if self.pending.len() >= MAX_PENDING {
                self.pending.pop_front();
            }
            self.pending.push_back(Event::ClearPermission {
                epoch,
                permission: *id,
            });
            return;
        }
        if !live {
            return;
        }
        let fallback;
        let agent = if agent.is_empty() {
            fallback = crate::i18n::fl!("core-notifications-agent");
            fallback.as_str()
        } else {
            agent
        };
        let chat = Chat {
            agent,
            pane: &self.context.pane,
            title: &self.context.title,
            workspace: &self.context.workspace,
        };
        let Some(notification) = decide(&chat, before, change, Privacy::Excerpt) else {
            return;
        };
        if notification.clear {
            return;
        }
        if self.pending.len() >= MAX_PENDING {
            self.pending.pop_front();
        }
        self.pending
            .push_back(Event::Notify(Box::new(notification.with_pr(pr))));
    }

    pub(super) fn take(&mut self) -> Vec<Event> {
        self.pending.drain(..).collect()
    }
}
