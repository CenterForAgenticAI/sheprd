//! An action button an agent puts in its reply, written as a line of its
//! own (`docs/rich-chat.md`, Action buttons):
//!
//! ```text
//! The Android build is ready.
//! ::button[Install with OTA](https://example.com/ota/abc)
//! ::button[Open the PR](https://github.com/o/r/pull/1)
//! ```
//!
//! Consecutive button lines, blank lines between them allowed, draw as one
//! row of buttons; the first is the primary one. A tap opens the link as
//! the same link in prose would. A client that draws no buttons shows the
//! label as a link. Each reader of a reply skips code fences itself; this
//! is the rule for one line outside them.

/// The most characters a label may have; a line with a longer one is not a
/// button and shows as written.
pub const MAX_LABEL_CHARS: usize = 40;

/// The most bytes a destination may have.
pub const MAX_URL_BYTES: usize = 2_048;

/// The most buttons a reply draws; later button lines show as links.
pub const MAX_BUTTONS: usize = 8;

/// One `::button[label](url)` line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActionButton<'a> {
    /// The label, trimmed, 1 to [`MAX_LABEL_CHARS`] characters, without
    /// brackets or control characters.
    pub label: &'a str,
    /// The destination, trimmed, without whitespace or parentheses, 1 to
    /// [`MAX_URL_BYTES`] bytes. Whether it may be opened is the client's
    /// link rule.
    pub url: &'a str,
}

impl ActionButton<'_> {
    /// The button as an ordinary Markdown link, for a reader that draws
    /// no buttons.
    pub fn markdown(&self) -> String {
        format!("[{}]({})", self.label, self.url)
    }
}

/// The button `line` of an agent's reply draws: indented by three spaces at
/// most and no tab, then `::button[label](url)` and nothing after it but
/// spaces. `None` when the line is anything else.
pub fn button_line(line: &str) -> Option<ActionButton<'_>> {
    let trimmed = line.trim_start_matches(' ');
    if line.len() - trimmed.len() > 3 || trimmed.starts_with('\t') {
        return None;
    }
    let rest = trimmed.trim_end().strip_prefix("::button[")?;
    let (label, rest) = rest.split_once("](")?;
    let url = rest.strip_suffix(')')?;
    let label = label.trim();
    let url = url.trim();
    let label_ok = (1..=MAX_LABEL_CHARS).contains(&label.chars().count())
        && !label
            .chars()
            .any(|c| c.is_control() || c == '[' || c == ']');
    let url_ok = (1..=MAX_URL_BYTES).contains(&url.len())
        && !url
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || c == '(' || c == ')');
    (label_ok && url_ok).then_some(ActionButton { label, url })
}
