//! The names a sent prompt gives the pane, its tab, and a generated worktree
//! workspace: one line, cut at a word where one is near, so a tab strip,
//! sidebar, or phone's row shows it whole.

/// The most characters of the pane's title, which lists show cut further.
const TITLE: usize = 80;
/// The most characters of a tab or workspace label.
const LABEL: usize = sheprd_chat_protocol::naming::MAX_CHARS;

/// `prompt` as the pane's title: its words on one line, at most [`TITLE`]
/// characters; `None` when it has none.
pub(crate) fn title(prompt: &str) -> Option<String> {
    sheprd_chat_protocol::naming::prompt_title(prompt, TITLE)
}

/// The tab or workspace label for `title`, at most [`LABEL`] characters.
pub(crate) fn label(title: &str) -> String {
    sheprd_chat_protocol::naming::shorten(title, LABEL)
}

/// Whether the tab's `current` label is one a chat may replace: the agent's
/// name it opened with, the label this chat gave it last, or `numbered`,
/// Herdr's own name for the tab when it has none. Any other is the user's,
/// and stays, a number included.
pub(super) fn replaceable(
    current: &str,
    agent: &str,
    given: Option<&str>,
    numbered: Option<&str>,
) -> bool {
    current == agent || given == Some(current) || numbered == Some(current)
}

/// Whether `label` looks like the number Herdr names a tab with, so only
/// then is the tab's place asked for to tell it from one the user typed.
pub(super) fn number_like(label: &str) -> bool {
    !label.is_empty() && label.bytes().all(|byte| byte.is_ascii_digit())
}
