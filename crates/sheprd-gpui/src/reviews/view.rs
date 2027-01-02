//! One finding as the rail shows it, borrowed from the remote service's
//! answer or the worktree report it came in, so merging copies no text.

use chrono::{DateTime, Utc};
use sheprd_chat_protocol::{ReviewKind, ReviewSeverity, WorktreeReviewFinding};
use sheprd_review::{Finding, FindingKind, Severity};

#[derive(Clone, Copy, Debug)]
pub(crate) struct FindingView<'a> {
    pub(crate) id: &'a str,
    pub(crate) title: &'a str,
    pub(crate) body: &'a str,
    pub(crate) severity: Severity,
    pub(crate) kind: FindingKind,
    pub(crate) file_path: Option<&'a str>,
    pub(crate) line_start: Option<u32>,
    pub(crate) line_end: Option<u32>,
    pub(crate) repository: Option<&'a str>,
    pub(crate) pr_number: Option<u64>,
    pub(crate) url: Option<&'a str>,
    pub(crate) suggested_code: Option<&'a str>,
    pub(crate) rule: Option<&'a str>,
    pub(crate) created_at: Option<DateTime<Utc>>,
}

impl FindingView<'_> {
    pub(crate) fn location(&self) -> Option<String> {
        sheprd_review::location(self.file_path, self.line_start, self.line_end)
    }

    pub(crate) const fn is_security(&self) -> bool {
        matches!(self.kind, FindingKind::Security)
    }
}

impl<'a> From<&'a Finding> for FindingView<'a> {
    fn from(finding: &'a Finding) -> Self {
        Self {
            id: &finding.id,
            title: &finding.title,
            body: &finding.body,
            severity: finding.severity,
            kind: finding.kind,
            file_path: finding.file_path.as_deref(),
            line_start: finding.line_start,
            line_end: finding.line_end,
            repository: finding.repository.as_deref(),
            pr_number: finding.pr_number,
            url: finding.url.as_deref(),
            suggested_code: finding.suggested_code.as_deref(),
            rule: finding.rule.as_deref(),
            created_at: finding.created_at,
        }
    }
}

impl<'a> From<&'a WorktreeReviewFinding> for FindingView<'a> {
    fn from(finding: &'a WorktreeReviewFinding) -> Self {
        Self {
            id: &finding.id,
            title: &finding.title,
            body: &finding.body,
            severity: match finding.severity {
                ReviewSeverity::P0 => Severity::P0,
                ReviewSeverity::P1 => Severity::P1,
                ReviewSeverity::P2 => Severity::P2,
                ReviewSeverity::Info => Severity::Info,
            },
            kind: match finding.kind {
                ReviewKind::Security => FindingKind::Security,
                ReviewKind::Review => FindingKind::Review,
            },
            file_path: finding.file_path.as_deref(),
            line_start: finding.line_start,
            line_end: finding.line_end,
            repository: None,
            pr_number: None,
            url: None,
            suggested_code: finding.suggested_code.as_deref(),
            rule: finding.rule.as_deref(),
            created_at: finding
                .created_at
                .and_then(|secs| DateTime::from_timestamp(secs, 0)),
        }
    }
}
