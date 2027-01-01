//! One chat's findings from every enabled review service and any local
//! worktree agent review reports, merged: sorted by severity, and a finding
//! two sources both report (same file, line, and kind) shown once, tagged
//! with both. Remote findings filter to the chat's own pull requests; local
//! agent findings are already worktree-scoped. Open findings lead and
//! resolved findings fold under them.

use crate::i18n::fl;
use crate::reviews::{InsightsKey, store::ReviewStore};
use chrono::DateTime;
use sheprd_chat_protocol::{
    ReviewKind, ReviewSeverity, ReviewStatus, WorktreeReviewFinding, WorktreeReviewReport,
};
use sheprd_review::{ChatInsights, Finding, FindingKind, FindingStatus, Severity};
use std::borrow::Cow;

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

/// A finding with every reviewer source that reported it.
pub(crate) struct MergedFinding<'a> {
    pub(crate) finding: Cow<'a, Finding>,
    /// Id of the first source reporting it, which drafts its fix.
    pub(crate) service: Cow<'a, str>,
    /// Tags of every source reporting it, first one first.
    pub(crate) tags: Vec<String>,
    /// Names of every source reporting it, for the hover text.
    pub(crate) names: Vec<Cow<'a, str>>,
    /// Ids of every source reporting it, which tags and names follow.
    services: Vec<Cow<'a, str>>,
    /// Every `(report_id, finding_id)` pair from local worktree agent review
    /// reports represented by this row, enabling manual resolve/reopen of all
    /// deduplicated local findings together.
    pub(crate) local_refs: Vec<(String, String)>,
}

impl MergedFinding<'_> {
    /// Id unique across sources: `service:finding` (or `local:report:finding`).
    pub(crate) fn qualified_id(&self) -> String {
        qualified_id(&self.service, &self.finding.id)
    }

    /// Stable, bounded `report_id:finding_id` key (at most 129 bytes) when
    /// backed by one or more local worktree agent review findings; the host
    /// expands it via [`ChatReviews::resolve_targets`] into every represented
    /// `(report_id, finding_id)` pair.
    pub(crate) fn resolve_id(&self) -> Option<String> {
        self.local_refs
            .first()
            .map(|(report, finding)| format!("{report}:{finding}"))
    }

    /// Display name of the source that owns [`Self::finding`] (`self.service`).
    pub(crate) fn source_name(&self) -> &str {
        self.services
            .iter()
            .position(|id| id == &self.service)
            .and_then(|idx| self.names.get(idx))
            .map(Cow::as_ref)
            .unwrap_or(self.service.as_ref())
    }
}

/// `service:finding`, the id a mod or row names a finding by.
fn qualified_id(service: &str, finding: &str) -> String {
    format!("{service}:{finding}")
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
}

impl ChatReviews<'_> {
    /// Whether any local worktree agent review report is present.
    pub(crate) fn has_local_reviews(&self) -> bool {
        !self.local_reports.is_empty()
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

    /// Whether the header's `Fix all` button is offered: whenever open findings
    /// exist and either reads are complete or local agent findings are present.
    pub(crate) fn can_fix_all(&self) -> bool {
        !self.findings.is_empty() && (!self.incomplete() || self.has_local_reviews())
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

    /// The section's summary: the open count, why it may be wrong, or the
    /// confidence when nothing is open.
    pub(crate) fn summary_label(&self) -> String {
        let total = self.findings.len();
        if total > 0 && self.has_local_reviews() {
            return fl!("reviews-rail-open-count", count = total);
        }
        if self.services.iter().any(|s| !s.local && s.needs_sign_in) {
            return fl!("reviews-rail-sign-in-again");
        }
        if self
            .services
            .iter()
            .any(|s| !s.local && s.signed_in && !s.failed && s.insights.is_none())
        {
            return fl!("reviews-rail-loading");
        }
        if self.incomplete() {
            return fl!("reviews-rail-incomplete");
        }
        if total == 0
            && let Some(confidence) = self.confidence_label()
        {
            return confidence;
        }
        fl!("reviews-rail-open-count", count = total)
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

    /// Expands a row's bounded `resolve_id` (`report_id:finding_id`) into every
    /// local worktree `(report_id, finding_id)` represented by that merged row.
    pub(crate) fn resolve_targets(&self, resolve_id: &str) -> Vec<(String, String)> {
        let pair = resolve_id.split_once(':');
        if let Some(merged) = self.findings.iter().chain(&self.resolved).find(|m| {
            m.resolve_id().as_deref() == Some(resolve_id)
                || pair.is_some_and(|(r, f)| m.local_refs.iter().any(|(mr, mf)| mr == r && mf == f))
        }) {
            return merged.local_refs.clone();
        }
        pair.map(|(r, f)| vec![(r.to_owned(), f.to_owned())])
            .unwrap_or_default()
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

        let mut findings = match key {
            Some(key) => mine(merge_remote(&services, open), key),
            None => Vec::new(),
        };
        let mut resolved = match key {
            Some(key) => mine(merge_remote(&services, resolved), key),
            None => Vec::new(),
        };

        let mut local_reports = Vec::with_capacity(local.len());
        for report in local {
            local_reports.push((report.id.as_str(), report.name.as_str()));
            let tag = report.short_tag();
            services.push(ServiceView {
                id: report.id.as_str(),
                name: report.name.as_str(),
                tag: tag.clone(),
                insights: None,
                signed_in: true,
                can_review: false,
                failed: false,
                needs_sign_in: false,
                local: true,
            });
            let source_id = format!("local:{}", report.id);
            for raw in &report.findings {
                let target = match raw.status {
                    ReviewStatus::Open => &mut findings,
                    ReviewStatus::Resolved => &mut resolved,
                };
                merge_local_finding(
                    target,
                    local_to_finding(raw),
                    &source_id,
                    &report.id,
                    &report.name,
                    &tag,
                );
            }
        }
        sort_merged(&mut findings);
        sort_merged(&mut resolved);

        ChatReviews {
            services,
            findings,
            resolved,
            local_reports,
        }
    }
}

fn local_to_finding(raw: &WorktreeReviewFinding) -> Finding {
    Finding {
        id: raw.id.clone(),
        title: raw.title.clone(),
        body: raw.body.clone(),
        severity: match raw.severity {
            ReviewSeverity::P0 => Severity::P0,
            ReviewSeverity::P1 => Severity::P1,
            ReviewSeverity::P2 => Severity::P2,
            ReviewSeverity::Info => Severity::Info,
        },
        kind: match raw.kind {
            ReviewKind::Security => FindingKind::Security,
            ReviewKind::Review => FindingKind::Review,
        },
        status: match raw.status {
            ReviewStatus::Open => FindingStatus::Open,
            ReviewStatus::Resolved => FindingStatus::Addressed,
        },
        file_path: raw.file_path.clone(),
        line_start: raw.line_start,
        line_end: raw.line_end,
        repository: None,
        pr_number: None,
        url: None,
        suggested_code: raw.suggested_code.clone(),
        rule: raw.rule.clone(),
        created_at: raw
            .created_at
            .and_then(|secs| DateTime::from_timestamp(secs, 0)),
    }
}

fn normalize_path(path: Option<&str>) -> Option<&str> {
    let raw = path?.trim();
    let trimmed = raw.strip_prefix("./").unwrap_or(raw);
    (!trimmed.is_empty()).then_some(trimmed)
}

fn same_location_and_kind(a: &Finding, b: &Finding, require_same_pr: bool) -> bool {
    let path_a = normalize_path(a.file_path.as_deref());
    let path_b = normalize_path(b.file_path.as_deref());
    path_a.is_some()
        && path_a == path_b
        && (b.line_start.is_some() || b.title == a.title)
        && a.line_start == b.line_start
        && (!require_same_pr || (a.repository == b.repository && a.pr_number == b.pr_number))
        && a.is_security() == b.is_security()
}

fn merge_local_finding<'a>(
    merged: &mut Vec<MergedFinding<'a>>,
    finding: Finding,
    source_id: &str,
    report_id: &'a str,
    report_name: &'a str,
    tag: &str,
) {
    let local_ref = (report_id.to_owned(), finding.id.clone());
    let same = merged.iter_mut().find(|m| {
        !m.services.iter().any(|s| s == source_id)
            && same_location_and_kind(&m.finding, &finding, false)
    });
    match same {
        Some(existing) => {
            existing.services.push(Cow::Owned(source_id.to_owned()));
            existing.tags.push(tag.to_owned());
            existing.names.push(Cow::Borrowed(report_name));
            if !existing.local_refs.contains(&local_ref) {
                existing.local_refs.push(local_ref);
            }
            if finding.severity < existing.finding.severity {
                // Keep any remote PR identity/conversation link on the merged
                // row so Next recommendations and PR links still track it.
                let mut replacement = finding;
                if replacement.repository.is_none() {
                    replacement.repository = existing.finding.repository.clone();
                }
                if replacement.pr_number.is_none() {
                    replacement.pr_number = existing.finding.pr_number;
                }
                if replacement.url.is_none() {
                    replacement.url = existing.finding.url.clone();
                }
                existing.finding = Cow::Owned(replacement);
                existing.service = Cow::Owned(source_id.to_owned());
            }
        }
        None => merged.push(MergedFinding {
            finding: Cow::Owned(finding),
            service: Cow::Owned(source_id.to_owned()),
            tags: vec![tag.to_owned()],
            names: vec![Cow::Borrowed(report_name)],
            services: vec![Cow::Owned(source_id.to_owned())],
            local_refs: vec![local_ref],
        }),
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
fn belongs_to(finding: &Finding, key: &InsightsKey) -> bool {
    let Some(number) = finding.pr_number else {
        return false;
    };
    key.pulls.iter().any(|(repo, pull)| {
        *pull == number
            && finding
                .repository
                .as_deref()
                .is_none_or(|r| r.eq_ignore_ascii_case(repo))
    })
}

/// The findings `pick` takes from each remote service, deduplicated by
/// location and kind.
fn merge_remote<'a>(
    services: &[ServiceView<'a>],
    pick: fn(&'a ChatInsights) -> Vec<&'a Finding>,
) -> Vec<MergedFinding<'a>> {
    let mut merged: Vec<MergedFinding<'a>> = Vec::new();
    for service in services {
        let Some(insights) = service.insights else {
            continue;
        };
        for finding in pick(insights) {
            let same = merged.iter_mut().find(|m| {
                !m.services.iter().any(|s| s == service.id)
                    && same_location_and_kind(&m.finding, finding, true)
            });
            match same {
                Some(existing) => {
                    existing.services.push(Cow::Borrowed(service.id));
                    existing.tags.push(service.tag.clone());
                    existing.names.push(Cow::Borrowed(service.name));
                    // The more severe report speaks for both.
                    if finding.severity < existing.finding.severity {
                        existing.finding = Cow::Borrowed(finding);
                        existing.service = Cow::Borrowed(service.id);
                    }
                }
                None => merged.push(MergedFinding {
                    finding: Cow::Borrowed(finding),
                    service: Cow::Borrowed(service.id),
                    tags: vec![service.tag.clone()],
                    names: vec![Cow::Borrowed(service.name)],
                    services: vec![Cow::Borrowed(service.id)],
                    local_refs: Vec::new(),
                }),
            }
        }
    }
    sort_merged(&mut merged);
    merged
}

fn sort_merged(merged: &mut [MergedFinding<'_>]) {
    merged.sort_by(|a, b| {
        let (a, b) = (&*a.finding, &*b.finding);
        a.severity
            .cmp(&b.severity)
            .then_with(|| b.is_security().cmp(&a.is_security()))
            .then_with(|| b.created_at.cmp(&a.created_at))
            .then_with(|| a.id.cmp(&b.id))
    });
}
