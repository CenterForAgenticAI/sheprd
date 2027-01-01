use sheprd_chat_protocol::{AGENT_CHAT_ENV, RailError, Rejection, ReviewError};
use std::io;

pub(crate) type Result<T, E = Error> = std::result::Result<T, E>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("the chat ended the connection before it answered")]
    Closed,
    #[error("the chat is not running or cannot be reached")]
    Connect(#[source] io::Error),
    #[error("GitHub did not answer: {0}")]
    GitHub(#[from] sheprd_client::gh::Error),
    #[error("GitHub's answer is not JSON")]
    GitHubAnswer,
    #[error("{AGENT_CHAT_ENV} does not name a chat")]
    InvalidEndpoint,
    #[error("not a GitHub pull request address, such as https://github.com/OWNER/REPO/pull/7")]
    InvalidUrl,
    #[error("talking to the chat failed")]
    Io(#[from] io::Error),
    #[error("more than one chat runs in a pane named {0}: name it by its endpoint id")]
    ManyPaneChats(String),
    #[error("{AGENT_CHAT_ENV} is not set: run this as the agent of a Sheprd chat")]
    NoChat,
    #[error("neither XDG_STATE_HOME nor HOME is set, so the chat cannot be found")]
    NoEndpointDir,
    #[error("no running chat was found in pane {0} on this computer")]
    NoPaneChat(String),
    #[error("GitHub does not show that pull request to this account")]
    NoPullRequest,
    #[error("no review finding `{report_id}:{finding_id}` exists for this worktree")]
    NoReviewFinding {
        report_id: String,
        finding_id: String,
    },
    #[error("no review report `{0}` exists for this worktree")]
    NoReviewReport(String),
    #[error(
        "not run by a Sheprd chat's agent: name a chat with --pane ID, or a worktree with --cwd PATH"
    )]
    NoRailTarget,
    #[error("could not open {path}: {source}")]
    Open { path: String, source: io::Error },
    #[error("the panel is not valid: {0}")]
    Panel(#[from] RailError),
    #[error("the panel JSON is not valid: {0}")]
    PanelJson(#[source] serde_json::Error),
    #[error("the review report is not valid: {0}")]
    Review(#[from] ReviewError),
    #[error("the review JSON is not valid: {0}")]
    ReviewJson(#[source] serde_json::Error),
    #[error("the chat sent a message this version cannot read")]
    Protocol(#[from] sheprd_chat_protocol::Error),
    #[error("the chat refused the connection")]
    Refused,
    #[error("the chat refused: {0}")]
    Rejected(Rejection),
    #[error("the chat did not answer in time")]
    Timeout,
}
