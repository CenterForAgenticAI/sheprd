//! An agent's reply line by line: which lines are prose, outside a code
//! fence, where its directives count.

use sheprd_chat_protocol::{
    action_button::button_line,
    directive::{self, Directive},
    next_step::next_line,
};
use std::borrow::Cow;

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
pub(crate) fn prose(text: &str) -> impl Iterator<Item = (&str, bool)> {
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
