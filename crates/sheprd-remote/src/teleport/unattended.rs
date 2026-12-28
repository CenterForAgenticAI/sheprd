//! A move nobody reviews. An agent asked for it and the person allowed such
//! moves beforehand, so whatever the review would leave to a person refuses
//! the move here, before anything starts; and the chat that asked is told
//! how it ended.

use super::{
    chat,
    error::{Error, Result, Step},
    git,
    job::{Action, Candidate, Destination, GitHubAccess, Place, Review},
    launch::Work,
    remote::{MatchReason, RepoIdentity},
};
use sheprd_chat_protocol::{CommandId, EndpointId, MoveNews, thread::transfer::Live};
use std::sync::atomic::AtomicBool;

/// What a person would have to decide.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum Refusal {
    // keep-sorted start
    /// The dialog shows them. Nobody would see what the source says they are.
    #[error(
        "{program} was started with extra arguments, which would go along to {host}. A person decides that in the Teleport dialog."
    )]
    Arguments { program: String, host: String },
    /// They may be what restricts it, so it must not go on alone without them.
    #[error(
        "{program} may have been started with extra arguments, which would not go along to {host}. A person decides that in the Teleport dialog."
    )]
    ArgumentsLost { program: String, host: String },
    #[error("The chat that asked would not go along, so nobody could go on with the work there.")]
    AskerStays,
    #[error("{program} would start again on {host}. A person decides that in the Teleport dialog.")]
    CommandAgain { program: String, host: String },
    #[error(
        "{host} needs a GitHub token copied to it. A person decides that in the Teleport dialog."
    )]
    GitHubToken { host: String },
    #[error("{host} cannot reach the repository on GitHub.")]
    GitHubUnavailable { host: String },
    #[error("{program} would lose its conversation on {host}.")]
    HistoryLost { program: String, host: String },
    #[error("Only the repository’s name matches on {host}, so it may be another project.")]
    NameMatch { host: String },
    #[error("{program} is not installed on {host}.")]
    ProgramMissing { program: String, host: String },
    /// The move would reset a checkout there and close its tabs.
    #[error(
        "{host} still has the checkout this work left there, which the move would replace. A person decides that in the Teleport dialog."
    )]
    Reclaim { host: String },
    #[error("Several repositories on {host} match. A person chooses one in the Teleport dialog.")]
    SeveralRepositories { host: String },
    // keep-sorted end
}

/// The one place on a host the worktree can go without asking.
pub fn sole(candidates: Vec<Candidate>) -> Result<Candidate> {
    let mut candidates = candidates.into_iter();
    let first = candidates.next().ok_or(Error::WorkspaceGone)?;
    let host = first.place.label.clone();
    if candidates.next().is_some() {
        return Err(Refusal::SeveralRepositories { host }.into());
    }
    match &first.destination {
        Destination::Open {
            reason: MatchReason::Name,
            ..
        } => Err(Refusal::NameMatch { host }.into()),
        Destination::Reclaim { .. } => Err(Refusal::Reclaim { host }.into()),
        Destination::Open { .. } | Destination::Arrive(_) => Ok(first),
    }
}

/// Whether the reviewed move leaves nothing to decide, and carries `asker`.
pub fn check(destination: &Candidate, review: &Review, asker: &EndpointId) -> Result<(), Refusal> {
    let host = || destination.place.label.clone();
    match review.github {
        GitHubAccess::Direct => {}
        GitHubAccess::Token => return Err(Refusal::GitHubToken { host: host() }),
        GitHubAccess::Unavailable => return Err(Refusal::GitHubUnavailable { host: host() }),
    }
    let mut carried = false;
    for pane in review.panes() {
        // i18n: data
        let program = || pane.work.program().unwrap_or("shell").to_owned();
        let arguments = match &pane.work {
            Work::Chat(chat) => chat.arguments(),
            Work::Session { flags, .. } => flags,
            Work::Shell | Work::Agent { .. } | Work::Command(_) => &[],
        };
        let starts = matches!(
            &pane.action,
            Action::Resume(_) | Action::ResumeChat(_) | Action::NewChat(_)
        );
        if starts && !arguments.is_empty() {
            return Err(Refusal::Arguments {
                program: program(),
                host: host(),
            });
        }
        if starts && matches!(&pane.work, Work::Session { plain: false, .. }) {
            return Err(Refusal::ArgumentsLost {
                program: program(),
                host: host(),
            });
        }
        match &pane.action {
            Action::Shell | Action::Resume(_) => {}
            Action::ResumeChat(_) => {
                carried |= matches!(&pane.work, Work::Chat(chat) if chat.endpoint() == asker);
            }
            Action::NewChat(_) => {
                if matches!(&pane.work, Work::Chat(chat) if chat.has_history()) {
                    return Err(Refusal::HistoryLost {
                        program: program(),
                        host: host(),
                    });
                }
            }
            Action::Handoff { .. } => {
                return Err(Refusal::HistoryLost {
                    program: program(),
                    host: host(),
                });
            }
            Action::Start(_) | Action::Run(_) => {
                return Err(Refusal::CommandAgain {
                    program: program(),
                    host: host(),
                });
            }
            Action::Missing(program) => {
                return Err(Refusal::ProgramMissing {
                    program: program.clone(),
                    host: host(),
                });
            }
        }
    }
    if carried {
        Ok(())
    } else {
        Err(Refusal::AskerStays)
    }
}

/// Fails unless `place` can tell a chat how a move ended.
pub fn tells(place: &Place, cancelled: &AtomicBool) -> Result<()> {
    chat::teller(place, cancelled)
}

/// What decides about a waiting move, read where the worktree is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Standing {
    /// The repository as every host knows it.
    pub identity: RepoIdentity,
    /// Whether no chat there runs, waits for, or has queued anything. The
    /// status a daemon reports leaves out what a chat runs in the background.
    pub idle: bool,
}

/// Reads the repository at `repo_key` and the worktree's chats on `place`:
/// the `asker`, which must answer and be tellable, and the `others`, of which
/// one that ended does not. The move checks them all again.
pub fn standing(
    place: &Place,
    repo_key: &str,
    repo_label: &str,
    asker: &EndpointId,
    others: &[EndpointId],
    cancelled: &AtomicBool,
) -> Result<Standing> {
    tells(place, cancelled)?;
    let mut idle = chat::live(place, Step::Discover, asker, cancelled)?.idle;
    for other in others.iter().filter(|other| *other != asker) {
        if !idle {
            break;
        }
        match chat::live(place, Step::Discover, other, cancelled) {
            Ok(live) => idle = live.idle,
            Err(Error::Cancelled) => return Err(Error::Cancelled),
            Err(error) => tracing::debug!(%error, "a chat beside the asking one did not answer"),
        }
    }
    let key = repo_key.to_owned();
    let mut remotes = git::remotes(&place.host, std::slice::from_ref(&key), cancelled)?;
    Ok(Standing {
        identity: RepoIdentity {
            name: repo_label.to_owned(),
            remotes: remotes.remove(&key).unwrap_or_default(),
        },
        idle,
    })
}

/// What the chat at `endpoint` on `place` says of itself now.
pub fn live(place: &Place, endpoint: &EndpointId, cancelled: &AtomicBool) -> Result<Live> {
    chat::live(place, Step::Discover, endpoint, cancelled)
}

/// Tells the chat at `endpoint` on `place` the news. The chat takes one `id`
/// once, so a connection lost on the way to its answer is tried again.
pub fn tell(
    place: &Place,
    endpoint: &EndpointId,
    id: CommandId,
    news: &MoveNews,
    cancelled: &AtomicBool,
) -> Result<()> {
    chat::tell(place, endpoint, id, news, cancelled)
        .or_else(|_| chat::tell(place, endpoint, id, news, cancelled))
}
