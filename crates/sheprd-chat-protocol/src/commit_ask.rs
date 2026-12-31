//! A commit or tag that waits for the person's word before this computer
//! signs it (`docs/remote-signing-plan.md`): Git's signing helper asks the
//! chat the agent runs in, which puts it before the person on every client.

use serde::{Deserialize, Serialize};

/// The option ids of a commit's permission request.
pub const COMMIT_SIGN: &str = "commit_sign";
pub const COMMIT_DENY: &str = "commit_deny";
/// The most commits waiting in one chat at once.
pub const MAX_COMMITS_WAITING: usize = 8;
/// The longest line of an ask, in characters.
const MAX_LINE: usize = 200;

/// What the person is asked to have signed, as the helper reads it.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct CommitAsk {
    /// The tag's name, when it is a tag.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
    /// The message's first line.
    pub subject: String,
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
    /// where. Characters that do not show as themselves are left out.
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
        [question, line(&self.subject), place, line(&self.committer)]
            .into_iter()
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join("\n")
    }
}

fn line(text: &str) -> String {
    let shown = text
        .chars()
        .filter(|c| *c != '\n' && crate::shows(*c))
        .take(MAX_LINE)
        .collect::<String>();
    shown.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_title_names_the_commit_and_hides_nothing() {
        let ask = CommitAsk {
            subject: "fix: one\u{202e}\ntwo".into(),
            committer: "A <a@example.com>".into(),
            repository: Some("o/r".into()),
            branch: Some("main".into()),
            tag: None,
        };
        assert_eq!(
            ask.title(),
            "Sign this commit?\nfix: onetwo\no/r · main\nA <a@example.com>"
        );
        let tag = CommitAsk {
            tag: Some("v1".into()),
            ..CommitAsk::default()
        };
        assert_eq!(tag.title(), "Sign the tag v1?");
    }
}
