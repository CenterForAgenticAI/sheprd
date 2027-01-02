//! `sheprd chat pr` against the caller's chat: `error-chat-pull-requests.ftl`.

use super::Localize;
use crate::{chat::pull_requests::Error, i18n::fl};
use sheprd_chat_protocol::AGENT_CHAT_ENV;

impl Localize for Error {
    fn localize(&self) -> String {
        match self {
            // keep-sorted start
            Self::Closed => fl!("error-chat-pull-requests-closed"),
            Self::Connect(_) => fl!("error-chat-pull-requests-connect"),
            Self::GitHub(error) => {
                fl!(
                    "error-chat-pull-requests-github",
                    reason = error.to_string()
                )
            }
            Self::GitHubAnswer => fl!("error-chat-pull-requests-github-answer"),
            Self::InvalidEndpoint => fl!(
                "error-chat-pull-requests-invalid-endpoint",
                variable = AGENT_CHAT_ENV
            ),
            Self::InvalidUrl => fl!("error-chat-pull-requests-invalid-url"),
            Self::Io(_) => fl!("error-chat-pull-requests-io"),
            Self::ManyPaneChats(pane) => fl!(
                "error-chat-pull-requests-many-pane-chats",
                pane = pane.as_str()
            ),
            Self::NoChat => fl!(
                "error-chat-pull-requests-no-chat",
                variable = AGENT_CHAT_ENV
            ),
            Self::NoEndpointDir => fl!("error-chat-pull-requests-no-endpoint-dir"),
            Self::NoPaneChat(pane) => fl!(
                "error-chat-pull-requests-no-pane-chat",
                pane = pane.as_str()
            ),
            Self::NoPullRequest => fl!("error-chat-pull-requests-no-pull-request"),
            Self::NoRailTarget => fl!("error-chat-pull-requests-no-rail-target"),
            Self::NoReviewFinding {
                report_id,
                finding_id,
            } => fl!(
                "error-chat-pull-requests-no-review-finding",
                report = report_id.as_str(),
                finding = finding_id.as_str()
            ),
            Self::NoReviewReport(report) => fl!(
                "error-chat-pull-requests-no-review-report",
                report = report.as_str()
            ),
            Self::Open { path, source } => fl!(
                "error-chat-pull-requests-open",
                path = path.as_str(),
                reason = source.to_string()
            ),
            Self::Panel(error) => fl!("error-chat-pull-requests-panel", reason = error.to_string()),
            Self::PanelJson(error) => fl!(
                "error-chat-pull-requests-panel-json",
                reason = error.to_string()
            ),
            Self::Protocol(_) => fl!("error-chat-pull-requests-protocol"),
            Self::Refused => fl!("error-chat-pull-requests-refused"),
            Self::Rejected(rejection) => fl!(
                "error-chat-pull-requests-rejected",
                reason = rejection.localize()
            ),
            Self::Review(error) => fl!(
                "error-chat-pull-requests-review",
                reason = error.to_string()
            ),
            Self::ReviewJson(error) => fl!(
                "error-chat-pull-requests-review-json",
                reason = error.to_string()
            ),
            Self::Timeout => fl!("error-chat-pull-requests-timeout"),
            // keep-sorted end
        }
    }
}
