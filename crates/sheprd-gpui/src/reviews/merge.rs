//! One chat's findings from every enabled review service and any local
//! worktree agent review reports, merged: sorted by severity, and a finding
//! two sources both report (same file, line, and kind) shown once, tagged
//! with both. Remote findings filter to the chat's own pull requests; local
//! agent findings are already worktree-scoped. Open findings lead and
//! resolved findings fold under them.

use crate::i18n::fl;
use crate::reviews::{
    InsightsKey,
    merger::{MergedFinding, Merger, Pulls, Source},
    store::ReviewStore,
    view::FindingView,
};
use sheprd_chat_protocol::{ReviewStatus, WorktreeReviewReport};
use sheprd_review::{ChatInsights, Finding};

/// One reviewer source's part of a chat's review (either a remote review
/// service or a local worktree agent review report).
pub(crate) struct ServiceView<'a> {
    pub(crate) id: &'a str,
    pub(crate) name: &'a str,
    pub(crate) tag: String,
    pub(crate) insights: Option<&'a ChatInsights>,
    pub(crate) signed_in: bool,
    pub(crate) can_review: bool,
    /// Its last read failed: its findings may be missing.
    pub(crate) failed: bool,
    /// Its sign-in lacks a permission the reads need.
    pub(crate) needs_sign_in: bool,
    /// True for a worktree-scoped agent review report rather than a remote service.
    pub(crate) local: bool,
}

/// A chat's review across remote services and local worktree agent reviews.
pub(crate) struct ChatReviews<'a> {
    pub(crate) services: Vec<ServiceView<'a>>,
    /// Open findings, severity-sorted.
    pub(crate) findings: Vec<MergedFinding<'a>>,
    /// Resolved findings, severity-sorted.
    pub(crate) resolved: Vec<MergedFinding<'a>>,
    /// Local worktree agent review reports (`(id, name)`).
    pub(crate) local_reports: Vec<(&'a str, &'a str)>,
    /// A clear of the local reports was sent and not answered yet.
    pub(crate) clearing: bool,
}

impl ChatReviews<'_> {
    /// Whether any local worktree agent review report is present.
    pub(crate) fn has_local_reviews(&self) -> bool {
        !self.local_reports.is_empty()
    }

    /// Whether a local agent's finding is open.
    fn has_open_local(&self) -> bool {
        self.findings.iter().any(|m| !m.local_refs.is_empty())
    }

    /// Whether any remote review service is active for this chat's PRs.
    pub(crate) fn has_remote_services(&self) -> bool {
        self.services
            .iter()
            .any(|s| !s.local && (s.signed_in || s.insights.is_some()))
    }

    /// Whether any remote service or local agent review returned something to show.
    pub(crate) fn has_content(&self) -> bool {
        self.has_local_reviews()
            || self
                .services
                .iter()
                .any(|s| s.insights.is_some_and(ChatInsights::has_content))
    }

    /// Whether any remote service's read failed in part: findings may be
    /// missing, so an empty list never passes for a clean review.
    pub(crate) fn incomplete(&self) -> bool {
        self.services.iter().any(|s| {
            !s.local && (s.failed || (s.signed_in && s.insights.is_none_or(|i| i.incomplete)))
        })
    }

    /// Whether the header's `Fix all` button is offered: open findings exist,
    /// and either reads are complete or some of them are a local agent's,
    /// which are all here. The summary then still says remote ones may miss.
    pub(crate) fn can_fix_all(&self) -> bool {
        !self.findings.is_empty() && (!self.incomplete() || self.has_open_local())
    }

    /// Whether the Review button has a remote service to ask.
    pub(crate) fn can_review(&self) -> bool {
        self.services.iter().any(|s| !s.local && s.can_review)
    }

    /// Whether any remote service is signed in.
    pub(crate) fn signed_in(&self) -> bool {
        self.services.iter().any(|s| !s.local && s.signed_in)
    }

    /// Each service's best confidence score, as `(name, score)`.
    pub(crate) fn confidences(&self) -> Vec<(&str, u8)> {
        self.services
            .iter()
            .filter_map(|s| Some((s.name, s.insights?.best_confidence()?)))
            .collect()
    }

    /// Whether more than one reviewer source is in play, so rows show source tags.
    pub(crate) fn several(&self) -> bool {
        self.services.len() > 1
    }

    /// The confidence scores: `Confidence 4/5` from one service, each
    /// service's own (`Greptile 5/5 · Sheprd Reviewer 4/5`) from several.
    pub(crate) fn confidence_label(&self) -> Option<String> {
        let scores = self.confidences();
        match scores.as_slice() {
            [] => None,
            [(_, score)] if !self.several() => Some(fl!("reviews-rail-confidence", score = *score)),
            _ => Some(
                scores
                    .iter()
                    .map(|(name, score)| {
                        fl!(
                            "reviews-rail-confidence-from",
                            service = *name,
                            score = *score
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(" · "),
            ),
        }
    }

    /// Why the remote findings may be missing, when they may.
    fn remote_problem(&self) -> Option<String> {
        let mut remote = self.services.iter().filter(|s| !s.local);
        if remote.clone().any(|s| s.needs_sign_in) {
            return Some(fl!("reviews-rail-sign-in-again"));
        }
        if remote.any(|s| s.signed_in && !s.failed && s.insights.is_none()) {
            return Some(fl!("reviews-rail-loading"));
        }
        self.incomplete().then(|| fl!("reviews-rail-incomplete"))
    }

    /// The section's summary: the open count, why it may be wrong, or the
    /// confidence when nothing is open. An open local finding is counted
    /// whatever the remote reads did, beside what went wrong with them.
    pub(crate) fn summary_label(&self) -> String {
        let total = self.findings.len();
        let count = || fl!("reviews-rail-open-count", count = total);
        match self.remote_problem() {
            Some(problem) if self.has_open_local() => format!("{} · {problem}", count()),
            Some(problem) => problem,
            None if total == 0 => self.confidence_label().unwrap_or_else(count),
            None => count(),
        }
    }

    /// The open count alone, `2+` when remote findings may be missing.
    pub(crate) fn short_summary(&self) -> String {
        let more = if self.incomplete() { "+" } else { "" };
        format!("{}{more}", self.findings.len())
    }

    /// The footer: confidence, PR number, or the local review source names.
    pub(crate) fn footer_label(&self, primary_pr: Option<u64>) -> String {
        let mut parts: Vec<String> = [
            self.confidence_label(),
            primary_pr.map(|number| fl!("reviews-rail-pr", number = number)),
        ]
        .into_iter()
        .flatten()
        .collect();
        if parts.is_empty() && !self.local_reports.is_empty() {
            parts.push(
                self.local_reports
                    .iter()
                    .map(|(_, name)| *name)
                    .collect::<Vec<_>>()
                    .join(" · "),
            );
        }
        parts.join(" · ")
    }

    /// `+N more` past `rows` findings, or empty.
    pub(crate) fn more_label(&self, rows: usize) -> String {
        let total = self.findings.len();
        if total > rows {
            fl!("reviews-rail-more", count = total - rows)
        } else {
            String::new()
        }
    }

    /// What the toggle of the row `resolve_id` names does: the status to set,
    /// and the `(report, finding)` ids to set it on. None for a row that is
    /// gone or whose last toggle is not answered yet.
    pub(crate) fn toggle(&self, resolve_id: &str) -> Option<(ReviewStatus, Vec<(String, String)>)> {
        let (report, finding) = resolve_id.split_once(':')?;
        let row = |rows: &[MergedFinding<'_>]| {
            rows.iter()
                .find(|row| row.local_refs.contains(&(report, finding)))
                .filter(|row| !row.updating)
                .map(|row| {
                    row.local_refs
                        .iter()
                        .map(|(report, finding)| ((*report).to_owned(), (*finding).to_owned()))
                        .collect()
                })
        };
        row(&self.findings)
            .map(|ids| (ReviewStatus::Resolved, ids))
            .or_else(|| row(&self.resolved).map(|ids| (ReviewStatus::Open, ids)))
    }

    /// Marks the rows with a local finding `updating` says is being changed.
    pub(super) fn mark_pending(&mut self, clearing: bool, updating: impl Fn(&str, &str) -> bool) {
        self.clearing = clearing;
        for row in self.findings.iter_mut().chain(&mut self.resolved) {
            row.updating = row
                .local_refs
                .iter()
                .any(|(report, finding)| updating(report, finding));
        }
    }
}

impl ReviewStore {
    /// `key`'s findings across every enabled remote review service.
    #[cfg(test)]
    pub(crate) fn chat(&self, key: &InsightsKey) -> ChatReviews<'_> {
        self.chat_with_local(Some(key), &[])
    }

    /// Findings across every enabled remote review service (for `key`, if any)
    /// merged with worktree-scoped local agent review `local` reports.
    pub(crate) fn chat_with_local<'a>(
        &'a self,
        key: Option<&InsightsKey>,
        local: &'a [WorktreeReviewReport],
    ) -> ChatReviews<'a> {
        let mut services: Vec<ServiceView<'a>> = match key {
            Some(key) => self
                .services()
                .iter()
                .map(|state| ServiceView {
                    id: state.config.id.as_str(),
                    name: state.config.display_name(),
                    tag: state.config.short_tag(),
                    insights: state.get(key),
                    signed_in: state.is_signed_in(),
                    can_review: state.can_review(),
                    failed: state.read_failed(key),
                    needs_sign_in: state.needs_sign_in,
                    local: false,
                })
                .collect(),
            None => Vec::new(),
        };

        let remote = |pick| match key {
            Some(key) => mine(merge_remote(&services, pick), key),
            None => Vec::new(),
        };
        let mut findings = Merger::new(remote(open), Pulls::Together);
        let mut resolved = Merger::new(remote(resolved), Pulls::Together);

        let mut local_reports = Vec::with_capacity(local.len());
        for report in local {
            let (id, name) = (report.id.as_str(), report.name.as_str());
            local_reports.push((id, name));
            let tag = report.short_tag();
            for finding in &report.findings {
                let list = match finding.status {
                    ReviewStatus::Open => &mut findings,
                    ReviewStatus::Resolved => &mut resolved,
                };
                list.add(finding.into(), Source::Report(id), &tag, name);
            }
            services.push(ServiceView {
                id,
                name,
                tag,
                insights: None,
                signed_in: true,
                can_review: false,
                failed: false,
                needs_sign_in: false,
                local: true,
            });
        }

        ChatReviews {
            services,
            findings: findings.finish(),
            resolved: resolved.finish(),
            local_reports,
            clearing: false,
        }
    }
}

/// `insights`' open findings, security first.
fn open(insights: &ChatInsights) -> Vec<&Finding> {
    insights
        .security_findings
        .iter()
        .chain(&insights.review_findings)
        .collect()
}

/// `insights`' resolved findings.
fn resolved(insights: &ChatInsights) -> Vec<&Finding> {
    insights.resolved_findings.iter().collect()
}

/// The findings of `merged` on `key`'s pull requests: another pull
/// request's are not this chat's to fix, even from a service that reports
/// the whole repository.
fn mine<'a>(merged: Vec<MergedFinding<'a>>, key: &InsightsKey) -> Vec<MergedFinding<'a>> {
    merged
        .into_iter()
        .filter(|m| belongs_to(&m.finding, key))
        .collect()
}

/// Whether `finding` is on one of `key`'s pull requests.
fn belongs_to(finding: &FindingView<'_>, key: &InsightsKey) -> bool {
    let Some(number) = finding.pr_number else {
        return false;
    };
    key.pulls.iter().any(|(repo, pull)| {
        *pull == number
            && finding
                .repository
                .is_none_or(|r| r.eq_ignore_ascii_case(repo))
    })
}

/// The findings `pick` takes from each remote service, deduplicated by
/// location and kind.
fn merge_remote<'a>(
    services: &[ServiceView<'a>],
    pick: fn(&'a ChatInsights) -> Vec<&'a Finding>,
) -> Vec<MergedFinding<'a>> {
    let mut merged = Merger::new(Vec::new(), Pulls::Apart);
    for service in services {
        for finding in service.insights.into_iter().flat_map(pick) {
            merged.add(
                finding.into(),
                Source::Service(service.id),
                &service.tag,
                service.name,
            );
        }
    }
    merged.finish()
}
