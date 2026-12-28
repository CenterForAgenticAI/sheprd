//! Asks the person, once for each host, whether work may move there by
//! itself. The question is on the card of the move that wants it; only a
//! click there, Settings or the settings file answers it, never a command.

use super::{
    Stay,
    drive::{Next, WAITING},
    mover::Ending,
    queue::{Question, Queue, Queued, State},
    reason::Reason,
};
use crate::{
    SheprdWindow,
    config::{TeleportConfig, preferences::Preference},
    window::main_window::MainWindow,
};
use gpui::{Context, Window};
use std::time::{Duration, Instant};

/// How long a move waits for an answer. Its chat could work meanwhile, so
/// somebody away from the desk must not cost it long.
pub(super) const ANSWER_WAIT: Duration = Duration::from_secs(5 * 60);

/// Asks about the host `stay` names, or ends the move: for another reason,
/// for a command, which cannot wait that long, and when this very question
/// went without an answer before.
pub(super) fn wants_answer(
    queued: &mut Queued,
    stay: Reason,
    now: Instant,
    cx: &mut Context<SheprdWindow>,
) -> Next {
    let Reason::Stay(Stay::NotAnswered { endpoint_id, host }) = &stay else {
        return Next::End(stay);
    };
    let unanswered = &cx.default_global::<Queue>().unanswered;
    if !queued.terms.when_idle || unanswered.contains(endpoint_id) {
        return Next::End(stay);
    }
    queued.state = State::Asking(Question {
        endpoint_id: endpoint_id.clone(),
        host: host.clone(),
        until: now + ANSWER_WAIT,
    });
    cx.refresh_windows();
    Next::Keep
}

/// Goes on once the question is answered. The decision is made again then,
/// with the load of that moment.
pub(super) fn step_question(
    queued: &mut Queued,
    settings: &TeleportConfig,
    now: Instant,
    cx: &mut Context<SheprdWindow>,
) -> Option<Next> {
    let State::Asking(question) = &queued.state else {
        return None;
    };
    if settings.answered(&question.endpoint_id) {
        // The wait for an answer takes nothing from the one for idle agents.
        queued.until = queued.until.max(now + ANSWER_WAIT);
        queued.state = WAITING;
        cx.refresh_windows();
    } else if now >= question.until {
        let (endpoint_id, host) = (question.endpoint_id.clone(), question.host.clone());
        let queue = cx.default_global::<Queue>();
        queue.unanswered.insert(endpoint_id.clone());
        return Some(Next::End(Stay::NotAnswered { endpoint_id, host }.into()));
    }
    Some(Next::Keep)
}

/// The ID of the host an ended move stayed for want of an answer about.
pub(super) fn asked_host(ending: &Ending) -> Option<&str> {
    match ending {
        Ending::Stayed(Reason::Stay(Stay::NotAnswered { endpoint_id, .. })) => Some(endpoint_id),
        _ => None,
    }
}

/// The host an ended move still has a question about, by ID and label.
pub(super) fn open_question<'a>(
    ending: &'a Ending,
    settings: &TeleportConfig,
) -> Option<(&'a str, &'a str)> {
    match ending {
        Ending::Stayed(Reason::Stay(Stay::NotAnswered { endpoint_id, host }))
            if !settings.answered(endpoint_id) =>
        {
            Some((endpoint_id, host))
        }
        _ => None,
    }
}

impl SheprdWindow {
    /// Takes the person's answer: at once in every window, any of which may
    /// go on with the move, and in the settings file.
    pub(super) fn answer_auto_moves(
        &mut self,
        endpoint_id: String,
        allowed: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let known = self.config.teleport.clone();
        self.config.teleport.answer(&endpoint_id, allowed);
        let own = window.window_handle().window_id();
        for open in MainWindow::all(cx) {
            if open.window_id() != own {
                let _ = open.update(cx, |view, _, _| {
                    view.config.teleport.answer(&endpoint_id, allowed);
                });
            }
        }
        let queue = cx.default_global::<Queue>();
        queue.unanswered.remove(&endpoint_id);
        queue
            .ended
            .retain(|ended| asked_host(&ended.ending) != Some(&*endpoint_id));
        self.save_auto_move_answer(
            Preference::TeleportAutoMoveHost {
                id: endpoint_id,
                allowed,
                known,
            },
            cx,
        );
        cx.refresh_windows();
    }

    /// Not `save_preference`, which drops the write while a theme saves.
    #[cfg(not(test))]
    fn save_auto_move_answer(&mut self, answer: Preference, cx: &mut Context<Self>) {
        self.write_preference(move || crate::config::Config::save_preference(answer), cx);
    }

    #[cfg(test)]
    fn save_auto_move_answer(&mut self, answer: Preference, cx: &mut Context<Self>) {
        cx.default_global::<Queue>().saved.push(answer);
    }
}
