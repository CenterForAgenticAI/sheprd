//! Durations and turn summaries a chat shows, written from the typed values
//! herdr-chat-protocol keeps. Its `display` helpers write them in English
//! for herdr-acp's own view; the window writes them in its language.

use crate::i18n::fl;
use chrono::{DateTime, Local};
use sheprd_chat_protocol::{
    Author, EntryKind, OnceContext, OnceMark, Transcript, TurnEnd, TurnSummary, display,
};

/// `950ms`, `12s`, `3m 4s`, or `1h 2m`.
pub(crate) fn duration(ms: u64) -> String {
    let seconds = ms / 1000;
    match seconds {
        0 => fl!("chat-text-milliseconds", ms = ms),
        1..60 => fl!("chat-text-seconds", seconds = seconds),
        60..3600 => fl!(
            "chat-text-minutes",
            minutes = seconds / 60,
            seconds = seconds % 60
        ),
        _ => fl!(
            "chat-text-hours",
            hours = seconds / 3600,
            minutes = seconds % 3600 / 60
        ),
    }
}

/// The divider where another agent took over the conversation.
pub(crate) fn handoff(handoff: &sheprd_chat_protocol::HandedOver) -> String {
    let agent = handoff.to.display_name();
    if let Some(once) = &handoff.once {
        return match once {
            OnceMark::Began { model, context } => {
                let given = context_label(*context);
                let model = model.as_deref().unwrap_or(agent);
                fl!("chat-handoff-once", model = model, given = given)
            }
            OnceMark::Ended { model } => fl!(
                "chat-handoff-once-back",
                model = model.as_deref().unwrap_or(agent)
            ),
        };
    }
    let line = if handoff.resumed {
        fl!("chat-handoff-resumed", agent = agent, kept = handoff.kept)
    } else {
        fl!("chat-handoff-fresh", agent = agent, kept = handoff.kept)
    };
    if handoff.omitted == 0 {
        return line;
    }
    fl!(
        "chat-handoff-omitted",
        line = line,
        omitted = handoff.omitted
    )
}

/// How much of the conversation an agent answering once is given.
pub(crate) fn context_label(context: OnceContext) -> String {
    match context {
        OnceContext::Prompt => fl!("chat-handoff-once-prompt"),
        OnceContext::Short => fl!("chat-handoff-once-short"),
        OnceContext::Full => fl!("chat-handoff-once-full"),
    }
}

const MINUTE_MS: u64 = 60_000;

/// One deadline shared by the turn dividers drawn in a window. Only rendering
/// an age arms it, so a hidden transcript stops requesting refreshes.
#[derive(Default)]
pub(super) struct AgeClock {
    next_ms: std::cell::Cell<Option<u64>>,
}

impl AgeClock {
    pub(super) fn label(&self, ended_ms: Option<u64>, now_ms: u64) -> Option<String> {
        let ended_ms = ended_ms?;
        finished_at(ended_ms)?;
        let elapsed = now_ms.saturating_sub(ended_ms);
        let minutes = elapsed / MINUTE_MS;
        let next = now_ms
            .max(ended_ms)
            .saturating_add(MINUTE_MS - elapsed % MINUTE_MS);
        self.next_ms
            .set(Some(self.next_ms.get().map_or(next, |old| old.min(next))));
        Some(match minutes {
            0 => fl!("ago-now"),
            1..60 => fl!("ago-minutes", count = minutes),
            _ => fl!(
                "chat-text-hours-ago",
                hours = minutes / 60,
                minutes = format!("{:02}", minutes % 60)
            ),
        })
    }

    pub(super) fn refresh_due(&self, now_ms: u64) -> bool {
        if self.next_ms.get().is_some_and(|at| now_ms >= at) {
            self.next_ms.set(None);
            return true;
        }
        false
    }
}

fn finished_at(ms: u64) -> Option<DateTime<chrono::Utc>> {
    DateTime::from_timestamp_millis(i64::try_from(ms).ok()?)
}

/// The local time of day at `ms`, as the turn divider writes it.
pub(super) fn clock(ms: u64) -> Option<String> {
    finished_at(ms).map(|at| at.with_timezone(&Local).format("%H:%M").to_string())
}

/// When the prompt at `index` was sent, in Unix milliseconds: as this window
/// saw it arrive live, else from the turn it starts (its finished summary's
/// start `ended_ms - duration_ms`, or the running turn's `started_ms`). A
/// prompt steered into an already-running turn that was not seen live returns
/// `None` rather than borrowing the earlier turn's start.
pub(super) fn prompt_time_ms(
    transcript: &Transcript,
    index: usize,
    seen: &super::times::Seen,
) -> Option<u64> {
    let entry = transcript.entries.get(index)?;
    let is_user_prompt = |kind: &EntryKind| {
        matches!(
            kind,
            EntryKind::User { .. }
                | EntryKind::Image {
                    author: Author::User,
                    ..
                }
        )
    };
    if !is_user_prompt(&entry.kind) {
        return None;
    }
    if let Some(at) = seen.at(entry.id) {
        return Some(at);
    }
    let continued = transcript.session.as_ref().and_then(|s| s.continued);
    let is_boundary = |e: &sheprd_chat_protocol::Entry| {
        matches!(e.kind, EntryKind::Turn(_) | EntryKind::Handoff(_))
            || continued.is_some_and(|id| e.id == id)
    };
    for prev in transcript.entries[..index].iter().rev() {
        if is_boundary(prev) {
            break;
        }
        if is_user_prompt(&prev.kind) {
            return None;
        }
    }
    for next in &transcript.entries[index + 1..] {
        if let EntryKind::Turn(summary) = &next.kind {
            return summary
                .ended_ms
                .and_then(|ended| ended.checked_sub(summary.duration_ms));
        }
        if is_boundary(next) {
            return None;
        }
    }
    transcript.turn.map(|turn| turn.started_ms)
}

/// The local clock time (e.g. `17:39`) when the prompt at `index` was sent.
pub(super) fn prompt_time(
    transcript: &Transcript,
    index: usize,
    seen: &super::times::Seen,
) -> Option<String> {
    prompt_time_ms(transcript, index, seen).and_then(clock)
}

/// The turn divider includes the local finish time when the transcript records it.
pub(crate) fn turn(summary: &TurnSummary) -> String {
    let duration = duration(summary.duration_ms);
    let ended = match summary.end {
        TurnEnd::Done => fl!("chat-text-turn-done", duration = duration),
        TurnEnd::Cancelled => fl!("chat-text-turn-cancelled", duration = duration),
        TurnEnd::Limit => fl!("chat-text-turn-limit", duration = duration),
        TurnEnd::Refused => fl!("chat-text-turn-refused", duration = duration),
        TurnEnd::Failed => fl!("chat-text-turn-failed", duration = duration),
        TurnEnd::Other => fl!("chat-text-turn-other", duration = duration),
    };
    let ended = match &summary.model {
        Some(model) => fl!("chat-text-turn-model", model = model, turn = ended),
        None => ended,
    };
    let ended = match summary.ended_ms.and_then(clock) {
        Some(time) => fl!("chat-text-turn-time", turn = ended, time = time),
        None => ended,
    };
    let Some(tokens) = &summary.tokens else {
        return ended;
    };
    // Token counts in the protocol's short form: `950`, `18.6k`, `1.2M`.
    let (input, output) = (
        display::tokens(tokens.input),
        display::tokens(tokens.output),
    );
    if tokens.thought > 0 {
        fl!(
            "chat-text-turn-tokens-thinking",
            turn = ended,
            input = input,
            output = output,
            thought = display::tokens(tokens.thought)
        )
    } else {
        fl!(
            "chat-text-turn-tokens",
            turn = ended,
            input = input,
            output = output
        )
    }
}

#[cfg(test)]
mod tests;
