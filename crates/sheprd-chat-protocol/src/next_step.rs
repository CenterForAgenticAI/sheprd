//! The message an agent suggests the person send next, written as a hidden
//! line of its reply (`docs/rich-chat.md`, Suggested next message):
//!
//! ```text
//! Tests pass and the branch is pushed.
//! ::next Commit and open a PR
//! ```
//!
//! A client that shows it as a button says so in the prompt's origin
//! ([`crate::Origin::suggests`]). Every client hides the line, whether or
//! not it offers the button. Each reader of a reply skips code fences
//! itself; this is the rule for one line outside them.

/// The most characters a suggestion may have; a longer one is dropped, not
/// cut, and its line is still hidden.
pub const MAX_NEXT_CHARS: usize = 200;

/// What `line` of an agent's reply suggests when it is a `::next` line:
/// indented by three spaces at most and no tab, `::next`, and either
/// nothing or at least one space or tab and the suggestion. The text is
/// trimmed, and empty for a bare `::next`, which suggests nothing but is
/// still hidden. `None` when the line is anything else.
pub fn next_line(line: &str) -> Option<&str> {
    let trimmed = line.trim_start_matches(' ');
    if line.len() - trimmed.len() > 3 || trimmed.starts_with('\t') {
        return None;
    }
    let rest = trimmed.trim_end().strip_prefix("::next")?;
    (rest.is_empty() || rest.starts_with([' ', '\t'])).then(|| rest.trim())
}

/// `text`, a [`next_line`]'s, when it can be offered: 1 to
/// [`MAX_NEXT_CHARS`] characters.
pub fn offered(text: &str) -> Option<&str> {
    (1..=MAX_NEXT_CHARS)
        .contains(&text.chars().count())
        .then_some(text)
}
