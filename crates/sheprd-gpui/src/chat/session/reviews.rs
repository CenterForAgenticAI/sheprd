//! Review findings being resolved, reopened, or cleared: shown as pending
//! from the click until the chat's program answers.

use super::Session;
use sheprd_chat_protocol::Command;

/// Whether `command` changes what Review issues shows once answered.
pub(super) fn is_change(command: &Command) -> bool {
    matches!(
        command,
        Command::SetWorktreeReviewStatus { .. } | Command::RemoveWorktreeReview { .. }
    )
}

impl Session {
    /// Changes to review reports not answered yet.
    pub(crate) fn pending_reviews(&self) -> usize {
        self.pending
            .iter()
            .filter(|pending| is_change(&pending.command))
            .count()
    }

    /// Whether `finding` of `report` is being resolved or reopened.
    #[cfg(feature = "reviews")]
    pub(crate) fn updating_review(&self, report: &str, finding: &str) -> bool {
        self.pending.iter().any(|pending| {
            matches!(
                &pending.command,
                Command::SetWorktreeReviewStatus { report_id, finding_id, .. }
                    if report_id == report && finding_id == finding
            )
        })
    }

    /// Whether review reports are being cleared.
    #[cfg(feature = "reviews")]
    pub(crate) fn clearing_reviews(&self) -> bool {
        self.pending
            .iter()
            .any(|pending| matches!(pending.command, Command::RemoveWorktreeReview { .. }))
    }
}

#[cfg(all(test, feature = "reviews"))]
mod tests;
