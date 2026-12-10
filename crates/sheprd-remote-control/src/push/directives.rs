//! The effect directives an agent's reply may hold (`docs/rich-chat.md`,
//! Text size and effects), as far as a push cares: `::wizz` asks for the
//! person's attention, `::next` suggests the person's next message, and no
//! directive belongs in a notification's text.

use sheprd_chat_protocol::{
    action_button::{ActionButton, MAX_BUTTONS, button_line},
    directive::{self, Directive, Interaction},
    next_step::{next_line, offered},
};
use std::borrow::Cow;

/// Block directives that ask for urgent/time-sensitive attention on a phone.
const URGENT_BLOCKS: &[Interaction] = &[
    Interaction::Countdown,
    Interaction::Oauth,
    Interaction::Otp,
    Interaction::Secret,
    Interaction::Urgent,
];

/// The agent's suggested next message (`::next Commit and open a PR`): the
/// last `::next` line outside code that can be offered
/// ([`sheprd_chat_protocol::next_step`]). An empty or too long one suggests
/// nothing.
pub(crate) fn next_step(text: &str) -> Option<String> {
    prose(text)
        .filter(|(_, prose)| *prose)
        .filter_map(|(line, _)| next_line(line).and_then(offered))
        .last()
        .map(str::to_owned)
}

/// `text` without its `::next` lines outside code, and with each
/// `::button[label](url)` line as an ordinary link, for a client that shows
/// the rest as written: the phone web app, and a chat list row's excerpt.
pub(crate) fn without_next_steps(text: &str) -> String {
    prose(text)
        .filter(|(line, prose)| !(*prose && next_line(line).is_some()))
        .map(|(line, prose)| match button_line(line).filter(|_| prose) {
            Some(button) => Cow::Owned(button.markdown()),
            None => Cow::Borrowed(line),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// A stretch of an agent's reply as the phone web app draws it: Markdown,
/// or one row of action buttons.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Segment<'a> {
    Markdown(String),
    Buttons(Vec<ActionButton<'a>>),
}

/// [`without_next_steps`], split at its rows of action buttons: consecutive
/// `::button[label](url)` lines outside code, blank lines between them
/// allowed, make one row; `openable` says which destinations may be a
/// button. A button whose destination may not, or one beyond
/// [`MAX_BUTTONS`], stays in the Markdown as a link.
pub(crate) fn segments(text: &str, openable: impl Fn(&str) -> bool) -> Vec<Segment<'_>> {
    let mut out = Vec::new();
    let mut markdown: Vec<Cow<'_, str>> = Vec::new();
    let mut row: Vec<ActionButton<'_>> = Vec::new();
    // Blank lines seen since the row's last button, kept if the row ends.
    let mut blanks = 0;
    let mut drawn = 0;
    for (line, prose) in prose(text) {
        if prose && next_line(line).is_some() {
            continue;
        }
        let button = button_line(line).filter(|_| prose);
        if let Some(button) = button
            && drawn < MAX_BUTTONS
            && openable(button.url)
        {
            if row.is_empty() && !markdown.is_empty() {
                out.push(Segment::Markdown(markdown.join("\n")));
                markdown.clear();
            }
            drawn += 1;
            blanks = 0;
            row.push(button);
            continue;
        }
        if !row.is_empty() && line.trim().is_empty() {
            blanks += 1;
            continue;
        }
        if !row.is_empty() {
            out.push(Segment::Buttons(std::mem::take(&mut row)));
            markdown.extend(std::iter::repeat_n(Cow::Borrowed(""), blanks));
            blanks = 0;
        }
        markdown.push(match button {
            Some(button) => Cow::Owned(button.markdown()),
            None => Cow::Borrowed(line),
        });
    }
    if !row.is_empty() {
        out.push(Segment::Buttons(row));
    }
    if markdown.iter().any(|line| !line.trim().is_empty()) {
        out.push(Segment::Markdown(markdown.join("\n")));
    }
    out
}

/// The reply's link reference definitions (`[pr]: https://…`) outside
/// code, each on its own line, so a [`Segment::Markdown`] parsed on its own
/// still resolves a `[label][pr]` defined in another segment. A definition
/// draws nothing, so repeating it changes nothing else.
pub(crate) fn link_definitions(text: &str) -> String {
    prose(text)
        .filter(|(line, prose)| *prose && is_link_definition(line))
        .map(|(line, _)| line)
        .collect::<Vec<_>>()
        .join("\n")
}

/// Whether `line` opens a link reference definition: indented by three
/// spaces at most, then `[label]:`.
fn is_link_definition(line: &str) -> bool {
    let trimmed = line.trim_start_matches(' ');
    if line.len() - trimmed.len() > 3 {
        return false;
    }
    trimmed
        .strip_prefix('[')
        .and_then(|rest| rest.split_once("]:"))
        .is_some_and(|(label, _)| !label.trim().is_empty() && !label.contains(['[', ']']))
}

/// A code fence: its marker, and how long a run of it opened the fence.
#[derive(Clone, Copy)]
struct Fence {
    marker: char,
    length: usize,
}

impl Fence {
    /// The fence `line` opens: three or more backticks or tildes, indented
    /// by three spaces at most. A backtick run with another backtick after
    /// it is inline code, as in ```` ```git status``` ````, not a fence.
    fn open(line: &str) -> Option<Self> {
        let trimmed = line.trim_start_matches(' ');
        if line.len() - trimmed.len() > 3 {
            return None;
        }
        let marker = trimmed.chars().next().filter(|c| matches!(c, '`' | '~'))?;
        let length = trimmed.chars().take_while(|c| *c == marker).count();
        let info = &trimmed[length * marker.len_utf8()..];
        (length >= 3 && !(marker == '`' && info.contains('`'))).then_some(Self { marker, length })
    }

    /// Whether `line` closes the fence: a run of its marker at least as
    /// long, and nothing after it.
    fn closes(self, line: &str) -> bool {
        let trimmed = line.trim_start_matches(' ');
        let run = trimmed.chars().take_while(|c| *c == self.marker).count();
        run >= self.length && trimmed[run * self.marker.len_utf8()..].trim().is_empty()
    }
}

/// The lines of `text`, each with whether it is prose: outside a code
/// fence, where a directive counts.
fn prose(text: &str) -> impl Iterator<Item = (&str, bool)> {
    let mut fence: Option<Fence> = None;
    text.lines().map(move |line| match fence {
        Some(open) => {
            if open.closes(line) {
                fence = None;
            }
            (line, false)
        }
        None => {
            fence = Fence::open(line);
            if fence.is_some() {
                return (line, false);
            }
            // Text beside a bubble's effect name may open a code fence; the
            // opening line itself is still prose, a directive to read.
            if let Some(Directive::Bubble(opening)) = directive::line(line)
                && !opening.closed
            {
                fence = Fence::open(opening.text);
            }
            (line, true)
        }
    })
}

/// Whether the agent's reply asks for the person's urgent attention: a
/// `::wizz` line or an urgent interaction block (`:::urgent`, `:::otp`,
/// `:::oauth`, `:::secret`, `:::countdown`) outside code.
pub(super) fn wizzes(text: &str) -> bool {
    prose(text).any(|(line, prose)| {
        prose
            && match directive::line(line) {
                Some(Directive::Screen(effect)) => effect == directive::Screen::Wizz,
                Some(Directive::Interaction { kind, .. }) => URGENT_BLOCKS.contains(&kind),
                _ => false,
            }
    })
}

/// `text` without its directive lines, which only mean something drawn; an
/// interaction block's opening title and an action button's label stay as
/// readable text for push excerpts.
pub(super) fn without_directives(text: &str) -> String {
    let mut bubble = false;
    prose(text)
        .filter_map(|(line, prose)| {
            if !prose {
                return Some(line);
            }
            if let Some(button) = button_line(line) {
                return Some(button.label);
            }
            if bubble && let Some(end) = directive::bubble_end(line) {
                bubble = false;
                return shown(end);
            }
            match directive::line(line) {
                Some(Directive::Bubble(opening)) => {
                    bubble = !opening.closed;
                    shown(opening.text)
                }
                Some(Directive::Interaction { title, .. }) => shown(title),
                Some(Directive::Close | Directive::Screen(_) | Directive::Cue(_)) => None,
                None if next_line(line).is_some() => None,
                None => Some(line),
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// `text`, a directive's, when there is any to show.
fn shown(text: &str) -> Option<&str> {
    (!text.is_empty()).then_some(text)
}

/// Live Activity metadata extracted from interaction blocks in an agent reply.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct LiveInteraction {
    pub(crate) progress_percent: Option<u8>,
    pub(crate) progress_done: bool,
    pub(crate) blocker_title: Option<String>,
    pub(crate) blocker_kind: Option<String>,
    pub(crate) blocker_auto_clear: bool,
}

/// Extracts `:::progress` and urgent blocker metadata (`:::urgent`, `:::otp`,
/// `:::oauth`, `:::secret`, `:::countdown`) from an agent reply for Live
/// Activity `ContentState` updates.
pub(crate) fn extract_live_interaction(text: &str) -> LiveInteraction {
    let mut out = LiveInteraction::default();
    let lines: Vec<(&str, bool)> = prose(text).collect();
    let mut i = 0;
    while i < lines.len() {
        let (line, is_prose) = lines[i];
        i += 1;
        if !is_prose {
            continue;
        }
        let Some(Directive::Interaction { kind, title }) = directive::line(line) else {
            continue;
        };
        let mut headers = Vec::new();
        while i < lines.len() {
            let (inner, inner_prose) = lines[i];
            i += 1;
            if inner_prose && directive::closes(inner) {
                break;
            }
            if let Some((k, v)) = inner.trim().split_once(':') {
                let k = k.trim();
                if !k.is_empty() && k.bytes().all(|b| b.is_ascii_lowercase() || b == b'_') {
                    headers.push((k, v.trim()));
                }
            }
        }
        if kind == Interaction::Progress {
            let mut percent = None;
            let mut done = false;
            for (k, v) in &headers {
                match *k {
                    "percent" => {
                        if let Ok(p) = v.trim_end_matches('%').parse::<u8>() {
                            percent = Some(p.min(100));
                        }
                    }
                    "done" => done = matches!(*v, "true" | "1" | "yes"),
                    _ => {}
                }
            }
            out.progress_done = done;
            out.progress_percent = if done { None } else { percent };
        } else if URGENT_BLOCKS.contains(&kind) {
            let mut preset: Option<&str> = None;
            let mut auto_clear = true;
            for (k, v) in &headers {
                match *k {
                    "preset" if !v.is_empty() => preset = Some(*v),
                    "auto_clear" => auto_clear = matches!(*v, "true" | "1" | "yes"),
                    _ => {}
                }
            }
            let default_title = match kind {
                Interaction::Otp => "Enter 2FA code",
                Interaction::Oauth => "Complete sign-in",
                Interaction::Secret => "Provide secret securely",
                Interaction::Countdown => "Confirm scheduled action",
                _ => "Action required",
            };
            let chosen_title = if title.is_empty() {
                default_title
            } else {
                title
            };
            out.blocker_title = Some(chosen_title.chars().take(120).collect());
            out.blocker_kind = Some(preset.unwrap_or(kind.name()).chars().take(32).collect());
            out.blocker_auto_clear = auto_clear;
        }
    }
    out
}
