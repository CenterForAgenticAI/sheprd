//! An automatic move as a command asks for it: the answer it waits for, and
//! what it says of a move already asked for.

use super::{
    Stay,
    mover::Ending,
    notice::moved_detail,
    queue::{self, Check, Queue, Queued, State, Subject, Terms},
    reason::{Reason, plain},
};
use crate::{
    SheprdWindow,
    browser::Scope,
    control::protocol::work::{TeleportDecision, TeleportMove, TeleportState},
    i18n::fl,
    teleport::text,
};
use gpui::{App, Context};
use sheprd_chat_protocol::EndpointId;
use std::time::Instant;

/// A decision being made for a command that starts nothing by itself.
pub(crate) struct Deciding {
    subject: Subject,
    terms: Terms,
    check: Check,
}

impl Deciding {
    pub(crate) fn start(
        view: &mut SheprdWindow,
        subject: Subject,
        terms: Terms,
        cx: &mut App,
    ) -> Self {
        let check = view.auto_check(&subject, cx);
        Self {
            subject,
            terms,
            check,
        }
    }

    /// The host it would move to, by ID and label, or why it would stay,
    /// once that is known. Records nothing.
    pub(crate) fn poll(
        &mut self,
        view: &SheprdWindow,
        now: Instant,
        cx: &App,
    ) -> Option<Result<(String, String), Reason>> {
        let standing = match view.poll_auto_check(&mut self.check, now)? {
            Ok(standing) => standing,
            Err(error) => return Some(Err(Reason::failed(error, None))),
        };
        Some(
            view.auto_target(
                &self.subject,
                &self.terms,
                self.check.sampling,
                &standing,
                cx,
            )
            .map(|target| (target.endpoint_id, target.label)),
        )
    }

    /// The decision as `--dry-run` prints it.
    pub(crate) fn describe(
        &self,
        decided: Result<(String, String), Reason>,
        idle: bool,
    ) -> TeleportDecision {
        let from = self.subject.place.label.clone();
        match decided {
            Ok((_, to)) => TeleportDecision {
                reason: if idle {
                    fl!("teleport-auto-would-move", host = to.as_str())
                } else {
                    fl!("teleport-auto-would-move-idle", host = to.as_str())
                },
                from,
                to: Some(to),
            },
            Err(Reason::Stay(Stay::NotAnswered { host, .. })) => TeleportDecision {
                reason: fl!("teleport-auto-would-ask", host = host.as_str()),
                from,
                to: Some(host),
            },
            Err(reason) => TeleportDecision {
                from,
                to: None,
                reason: reason.for_agent(),
            },
        }
    }

    pub(crate) fn subject(&self) -> &Subject {
        &self.subject
    }
}

/// The automatic move of `workspace`, or the last one that ended, with its
/// ID.
pub(crate) fn status(scope: &Scope, workspace: &str, cx: &App) -> Option<(u64, TeleportMove)> {
    let queue = cx.try_global::<Queue>()?;
    if let Some(queued) = queue
        .moves
        .iter()
        .find(|queued| queued.subject.is(scope, workspace))
    {
        return Some((queued.id, under_way(queued)));
    }
    queue
        .ended
        .iter()
        .rev()
        .find(|ended| ended.subject.is(scope, workspace))
        .map(|ended| {
            let (state, to, detail) = match &ended.ending {
                Ending::Moved(moved) => (
                    TeleportState::Moved,
                    Some(moved.host.clone()),
                    moved_detail(moved, &ended.subject.place.label, plain),
                ),
                Ending::Stayed(reason) => (TeleportState::Stayed, None, reason.for_agent()),
            };
            let told = TeleportMove {
                worktree: ended.subject.branch.clone(),
                from: ended.subject.place.label.clone(),
                to,
                state,
                detail: Some(detail),
                expires_in_seconds: None,
            };
            (ended.id, told)
        })
}

fn under_way(queued: &Queued) -> TeleportMove {
    let (state, to, detail) = match &queued.state {
        State::Waiting { .. } => (TeleportState::Queued, None, None),
        State::Checking { .. } | State::Saving(_) => (TeleportState::Deciding, None, None),
        State::Asking(question) => (
            TeleportState::Queued,
            None,
            Some(fl!("teleport-auto-asking", host = question.host.as_str())),
        ),
        State::Moving(running) => (
            TeleportState::Moving,
            Some(running.host.clone()),
            Some(text::step(running.step)),
        ),
    };
    let waits = !matches!(state, TeleportState::Moving);
    TeleportMove {
        worktree: queued.subject.branch.clone(),
        from: queued.subject.place.label.clone(),
        to,
        state,
        detail,
        expires_in_seconds: waits.then(|| {
            let until = match &queued.state {
                State::Asking(question) => question.until,
                _ => queued.until,
            };
            until.saturating_duration_since(Instant::now()).as_secs()
        }),
    }
}

/// Cancels a move for a command run in its worktree, by the chat `by` if it
/// ran in one. Only the chat that asked for the move reads in the answer that
/// it stays; for anybody else's command it still waits for the news.
pub(crate) fn cancel(id: u64, by: Option<&EndpointId>, cx: &mut Context<SheprdWindow>) -> bool {
    let asked = cx.try_global::<Queue>().is_some_and(|queue| {
        let mut moves = queue.moves.iter();
        moves.any(|queued| queued.id == id && Some(&queued.subject.asker) == by)
    });
    let cancelled = queue::cancel(id, !asked, cx);
    cx.refresh_windows();
    cancelled
}
