//! Whose words on a pull request may reach an agent on their own. Anyone can
//! comment on a public repository, and an agent that reads a comment may do
//! what it says, so only people the project let in and review bots known by
//! their exact account wake a chat's agent or show in what it reads. Everyone
//! else is [`PullAuthor::Outside`], for the person to look at first.

use crate::nudge::by_greptile;

/// Who wrote a comment or review, in words GitHub's users cannot choose.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum PullAuthor {
    /// The account `gh` is signed in as, which the agent writes with too.
    Own,
    /// Someone the project let in, in fixed words.
    Trusted(&'static str),
    /// A known review bot, by its product's name.
    Bot(&'static str),
    /// Anyone else, a deleted account and an unknown bot too.
    Outside,
}

/// Review bots besides Greptile, by the login GraphQL gives their GitHub App.
/// Bots that repeat what others wrote, such as `github-actions`, stay out.
const REVIEW_BOTS: [(&str, &str); 6] = [
    ("chatgpt-codex-connector", "Codex"),
    ("claude", "Claude"),
    ("coderabbitai", "CodeRabbit"),
    ("copilot-pull-request-reviewer", "Copilot"),
    ("cursor", "Cursor"),
    ("gemini-code-assist", "Gemini Code Assist"),
];

impl PullAuthor {
    /// Reads GitHub's account type (`kind`), `login`, and
    /// `authorAssociation` of an author, for the account `viewer`. A bot's
    /// association says nothing: GitHub gives installed ones `NONE`, as it
    /// does a stranger.
    pub fn of(
        kind: Option<&str>,
        login: Option<&str>,
        association: Option<&str>,
        viewer: Option<&str>,
    ) -> Self {
        let Some(login) = login else {
            return Self::Outside;
        };
        match kind {
            // A bot may share a person's login, so only a person is the
            // viewer.
            Some("User") if viewer == Some(login) => Self::Own,
            Some("User") => match association {
                Some("OWNER") => Self::Trusted("the repository's owner"),
                Some("MEMBER") => Self::Trusted("a member of its organization"),
                Some("COLLABORATOR") => Self::Trusted("a collaborator"),
                _ => Self::Outside,
            },
            Some("Bot") if by_greptile(kind, Some(login)) => Self::Bot("Greptile"),
            Some("Bot") => {
                let login = login.strip_suffix("[bot]").unwrap_or(login);
                REVIEW_BOTS
                    .iter()
                    .find(|(known, _)| *known == login)
                    .map_or(Self::Outside, |(_, name)| Self::Bot(name))
            }
            _ => Self::Outside,
        }
    }

    /// The authors of one thread, oldest first, as far as each may be
    /// trusted there: a bot answers whoever writes to it, so after someone
    /// from outside its words may be theirs. `whole` is whether the thread
    /// has no earlier comments than these, which may be an outsider's.
    pub fn in_thread(authors: &mut [Self], whole: bool) {
        let mut outsider = !whole;
        for author in authors {
            match author {
                Self::Outside => outsider = true,
                Self::Bot(_) if outsider => *author = Self::Outside,
                Self::Own | Self::Trusted(_) | Self::Bot(_) => {}
            }
        }
    }
}
