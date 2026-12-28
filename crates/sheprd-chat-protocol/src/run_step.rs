//! A suggestion (`::next`, [`crate::next_step`]) that runs a command
//! instead of prompting the agent, written as its label and then the
//! command as a shell shows it, in backticks:
//!
//! ```text
//! ::next Merge PR #830 `$ gh pr merge 830 --merge`
//! ```
//!
//! Choosing it runs the command where the chat runs
//! ([`crate::Command::RunCommand`]) and spends no tokens. A client that
//! predates this, or a chat whose program runs none
//! ([`crate::Transcript::runs_commands`]), sends the whole text to the
//! agent, which reads the same.

/// The longest command a chat runs, in bytes.
pub const MAX_LINE: usize = 4 * 1024;

/// A suggestion that runs a command.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RunStep<'a> {
    /// What the button says.
    pub label: &'a str,
    /// The command, as `sh -c` takes it.
    pub line: &'a str,
}

/// `text`, a suggestion, when it runs a command: a label, a space, and a
/// closing `` `$ command` ``, neither part empty, the command a
/// [`valid_line`] without backticks.
pub fn parse(text: &str) -> Option<RunStep<'_>> {
    let (label, line) = text.trim().strip_suffix('`')?.split_once(" `$ ")?;
    let (label, line) = (label.trim(), line.trim());
    (!label.is_empty() && !line.contains('`') && valid_line(line))
        .then_some(RunStep { label, line })
}

/// `label` and `line` as the text of a suggestion, which [`parse`] reads.
pub fn text(label: &str, line: &str) -> String {
    format!("{label} `$ {line}`")
}

/// Whether a chat may run `line`: one line, not empty or over
/// [`MAX_LINE`], with no character that hides what it does.
pub fn valid_line(line: &str) -> bool {
    !line.trim().is_empty()
        && line.len() <= MAX_LINE
        && !line.contains(['\n', '\r'])
        && crate::shows_as_written(line)
}

/// The pull request a suggestion's `label` says to merge and nothing more,
/// such as `Merge PR #830` or `Merge #830`, so two that say it differently
/// are offered once.
pub fn merges(label: &str) -> Option<u64> {
    let label = label.trim().to_ascii_lowercase();
    let rest = label.strip_prefix("merge ")?.trim_start();
    let rest = rest.strip_prefix("the ").unwrap_or(rest);
    let rest = ["pull request ", "pr "]
        .iter()
        .find_map(|name| rest.strip_prefix(name))
        .unwrap_or(rest);
    let number = rest.strip_prefix('#')?;
    (!number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()))
        .then(|| number.parse().ok())
        .flatten()
}
