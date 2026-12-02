//! A command that waits: a loop that sleeps between checks, a long pause
//! before one, or a command that watches until something ends, such as
//! `gh run watch`. Agents wait on CI this way for many minutes, and the
//! script they run says little at a glance, so this reads from its text what
//! it waits for, how often it checks, and for how long at most. It is a
//! guess from the words, never run, and bounded, as it is read every frame.

use crate::{i18n::fl, notifications::safe_text};

mod scan;
mod words;

/// Bytes of a command read; a script longer than this is cut.
const MAX_COMMAND: usize = 4096;

/// The shortest pause, outside a loop, that counts as waiting: a short one
/// only lets something settle.
const MIN_PAUSE_MS: u64 = 10_000;

/// Characters of a target the row names.
const MAX_TARGET: usize = 80;

/// What a waiting command waits for, as far as its text says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Poll {
    pub(super) target: Target,
    /// The pause between checks, for a loop.
    pub(super) every_ms: Option<u64>,
    /// The longest it can wait, when the command bounds it: a counted loop,
    /// a single pause, or a `timeout`.
    pub(super) limit_ms: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Target {
    /// A pull request's CI checks (`gh pr checks`).
    Checks(Option<u64>),
    /// A CI run (`gh run watch`, `gh run view`).
    Run(Option<String>),
    /// A pull request (`gh pr view`).
    Pull(u64),
    /// A server answering, by its address (`curl`, `nc -z`).
    Address(String),
    /// A file appearing (`test -f`).
    Path(String),
    /// Some other check, by its words.
    Command(String),
    /// Nothing but the pause.
    Pause,
}

impl Poll {
    /// What `command` waits for, or `None` if it does not look like it
    /// waits.
    pub(super) fn of(command: &str) -> Option<Self> {
        let mut scan = scan::Scan::default();
        scan.read(cut(command.trim(), MAX_COMMAND), 0);
        scan.finish()
    }

    /// What it waits for, in a few words, such as "Waiting for CI checks on
    /// #1827".
    pub(super) fn text(&self) -> String {
        match &self.target {
            Target::Checks(Some(number)) => fl!("chat-poll-checks", number = number.to_string()),
            Target::Checks(None) => fl!("chat-poll-checks-any"),
            Target::Run(Some(run)) => fl!("chat-poll-run", run = safe_text(run, MAX_TARGET)),
            Target::Run(None) => fl!("chat-poll-run-any"),
            Target::Pull(number) => fl!("chat-poll-pull", number = number.to_string()),
            Target::Address(address) => {
                fl!(
                    "chat-poll-address",
                    address = safe_text(address, MAX_TARGET)
                )
            }
            Target::Path(path) => fl!("chat-poll-path", path = safe_text(path, MAX_TARGET)),
            Target::Command(command) => {
                fl!(
                    "chat-poll-command",
                    command = safe_text(command, MAX_TARGET)
                )
            }
            Target::Pause => fl!("chat-poll-pause"),
        }
    }

    /// How often it checks, such as "every 1m", when it loops.
    pub(super) fn cadence(&self) -> Option<String> {
        self.every_ms
            .map(|every| fl!("chat-poll-every", interval = span(every)))
    }
}

/// A span of time as briefly as it reads: "30s", "5m", "1m 30s".
pub(super) fn span(ms: u64) -> String {
    let seconds = ms / 1000;
    match seconds {
        60..3600 if seconds.is_multiple_of(60) => fl!("chat-poll-minutes", minutes = seconds / 60),
        3600.. if seconds.is_multiple_of(3600) => fl!("chat-poll-hours", hours = seconds / 3600),
        _ => crate::chat::text::duration(ms),
    }
}

/// `text` cut to at most `max` bytes, at a character's edge.
fn cut(text: &str, max: usize) -> &str {
    if text.len() <= max {
        return text;
    }
    let end = (0..=max)
        .rev()
        .find(|end| text.is_char_boundary(*end))
        .unwrap_or(0);
    &text[..end]
}

#[cfg(test)]
mod tests;
