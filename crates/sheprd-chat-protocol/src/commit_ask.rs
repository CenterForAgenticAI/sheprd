//! A commit or tag that waits for the person's word before this computer
//! signs it (`docs/remote-signing-plan.md`): Git's signing helper asks the
//! chat the agent runs in, which puts it before the person on every client.

use serde::{Deserialize, Serialize};

/// The option ids of a commit's permission request.
pub const COMMIT_SIGN: &str = "commit_sign";
pub const COMMIT_DENY: &str = "commit_deny";
/// The most commits waiting in one chat at once.
pub const MAX_COMMITS_WAITING: usize = 8;
/// The longest part of an ask, in characters.
const MAX_LINE: usize = 200;
/// The longest line of an ask's title, in characters: a client that shows
/// fewer hides some of it. Two parts, what marks a cut, and what joins them.
pub const MAX_COMMIT_LINE: usize = 2 * MAX_LINE + 16;

/// What the person is asked to have signed, as the helper reads it.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct CommitAsk {
    /// The tag's name, when it is a tag.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
    /// The message's first line.
    pub subject: String,
    /// How many lines with text follow that one.
    #[serde(default)]
    pub more_lines: usize,
    /// Who wrote it, when that is not who commits it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    /// How much it changes, in Git's words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changes: Option<String>,
    /// Who commits it, as `Name <email>`.
    #[serde(default)]
    pub committer: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
}

impl CommitAsk {
    /// The request's title, which every client shows: what is signed, then
    /// where and by whom. What it leaves out, it says so: a cut line ends in
    /// `…`, and a character that does not show as itself becomes `\u{fffd}`.
    pub fn title(&self) -> String {
        let place = [&self.repository, &self.branch]
            .into_iter()
            .flatten()
            .map(|part| line(part))
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" · ");
        let question = match &self.tag {
            Some(tag) => format!("Sign the tag {}?", line(tag)),
            None => "Sign this commit?".to_owned(),
        };
        let more = match self.more_lines {
            0 => String::new(),
            1 => "(1 more line in the message)".to_owned(),
            count => format!("({count} more lines in the message)"),
        };
        let changes = self.changes.as_deref().map(line).unwrap_or_default();
        let author = self
            .author
            .as_deref()
            .map(|author| format!("Written by {}", line(author)))
            .unwrap_or_default();
        [
            question,
            line(&self.subject),
            more,
            changes,
            place,
            line(&self.committer),
            author,
        ]
        .into_iter()
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
    }
}

/// `text` on one line, saying where it hides or cuts any of it.
fn line(text: &str) -> String {
    let mut shown = text.trim().chars().map(|c| {
        if c != '\n' && crate::shows(c) {
            c
        } else {
            char::REPLACEMENT_CHARACTER
        }
    });
    let mut out: String = shown.by_ref().take(MAX_LINE).collect();
    if shown.next().is_some() {
        out.push('…');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Clients cut lines at that length, and would not say so.
    #[test]
    fn no_line_is_longer_than_clients_show() {
        let long = || "x".repeat(2 * MAX_LINE);
        let ask = CommitAsk {
            tag: Some(long()),
            subject: long(),
            more_lines: usize::MAX,
            author: Some(long()),
            changes: Some(long()),
            committer: long(),
            repository: Some(long()),
            branch: Some(long()),
        };
        let title = ask.title();
        assert_eq!(title.lines().count(), 7);
        for line in title.lines() {
            assert!(line.chars().count() <= MAX_COMMIT_LINE, "{line}");
        }
    }

    #[test]
    fn a_title_names_the_commit_and_hides_nothing() {
        let ask = CommitAsk {
            subject: "fix: one\u{202e}\ntwo".into(),
            committer: "A <a@example.com>".into(),
            repository: Some("o/r".into()),
            branch: Some("main".into()),
            ..CommitAsk::default()
        };
        assert_eq!(
            ask.title(),
            "Sign this commit?\nfix: one\u{fffd}\u{fffd}two\no/r · main\nA <a@example.com>"
        );
        let tag = CommitAsk {
            tag: Some("v1".into()),
            ..CommitAsk::default()
        };
        assert_eq!(tag.title(), "Sign the tag v1?");
        let long = CommitAsk {
            subject: "x".repeat(MAX_LINE + 1),
            more_lines: 2,
            author: Some("B <b@example.com>".into()),
            ..CommitAsk::default()
        };
        let cut = "x".repeat(MAX_LINE);
        assert_eq!(
            long.title(),
            format!(
                "Sign this commit?\n{cut}…\n(2 more lines in the message)\nWritten by B <b@example.com>"
            )
        );
    }
}
