//! What a reviewer writes to publish a report, by the `review_publish` tool
//! or `sheprd chat review publish`: ids, names, and times may be left out and
//! a few field names have short forms. Converting it checks every value, so a
//! mistake is named rather than published as something else.

use std::{collections::HashSet, str::FromStr};

use serde::Deserialize;

use super::{
    DEFAULT_REPORT_ID, MAX_REVIEW_FINDINGS, ReviewError, ReviewKind, ReviewSeverity, ReviewStatus,
    WorktreeReviewFinding, WorktreeReviewReport, clean_line,
};
use crate::rail::valid_id;

/// Characters of an unknown value its error repeats.
const SHOWN_VALUE: usize = 32;

/// A review report as its author writes it.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewReportInput {
    id: Option<String>,
    name: Option<String>,
    tag: Option<String>,
    summary: Option<String>,
    findings: Vec<FindingInput>,
    updated_at: Option<i64>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct FindingInput {
    id: Option<String>,
    title: Option<String>,
    severity: Option<String>,
    kind: Option<String>,
    status: Option<String>,
    #[serde(alias = "file", alias = "path")]
    file_path: Option<String>,
    #[serde(alias = "line")]
    line_start: Option<u32>,
    line_end: Option<u32>,
    rule: Option<String>,
    #[serde(alias = "description")]
    body: Option<String>,
    suggested_code: Option<String>,
    created_at: Option<i64>,
}

impl ReviewReportInput {
    /// The report to publish at `now` (Unix seconds), sanitized and valid.
    /// Findings without an id get a free `f-N` one.
    pub fn into_report(self, now: i64) -> Result<WorktreeReviewReport, ReviewError> {
        let id = self.id.unwrap_or_else(|| DEFAULT_REPORT_ID.to_owned());
        if !valid_id(&id) {
            return Err(ReviewError::InvalidId(id));
        }
        if self.findings.len() > MAX_REVIEW_FINDINGS {
            return Err(ReviewError::TooManyFindings);
        }
        let (default_name, default_kind) = if id.to_ascii_lowercase().contains("security") {
            ("Security review", ReviewKind::Security)
        } else {
            ("Review agent", ReviewKind::Review)
        };
        let mut taken: HashSet<String> = self
            .findings
            .iter()
            .filter_map(|finding| finding.id.clone())
            .collect();
        let findings = self
            .findings
            .into_iter()
            .enumerate()
            .map(|(index, mut finding)| {
                let id = finding
                    .id
                    .take()
                    .unwrap_or_else(|| free_id(index + 1, &mut taken));
                finding
                    .into_finding(id, default_kind, now)
                    .map_err(|source| ReviewError::Finding {
                        number: index + 1,
                        source: Box::new(source),
                    })
            })
            .collect::<Result<_, _>>()?;
        let mut report = WorktreeReviewReport {
            id,
            name: self
                .name
                .filter(|name| !name.trim().is_empty())
                .unwrap_or_else(|| default_name.to_owned()),
            tag: self.tag,
            summary: self.summary,
            findings,
            updated_at: Some(self.updated_at.unwrap_or(now)),
        };
        report.sanitize();
        report.validate()?;
        Ok(report)
    }
}

/// The first `f-N` from `number` on that no finding has.
fn free_id(number: usize, taken: &mut HashSet<String>) -> String {
    let mut number = number;
    loop {
        let id = format!("f-{number}");
        if taken.insert(id.clone()) {
            return id;
        }
        number += 1;
    }
}

impl FindingInput {
    fn into_finding(
        self,
        id: String,
        default_kind: ReviewKind,
        now: i64,
    ) -> Result<WorktreeReviewFinding, ReviewError> {
        if !valid_id(&id) {
            return Err(ReviewError::InvalidId(id));
        }
        let kind = parsed(self.kind)?.unwrap_or(default_kind);
        let severity = parsed(self.severity)?.unwrap_or(match kind {
            ReviewKind::Security => ReviewSeverity::P1,
            ReviewKind::Review => ReviewSeverity::Info,
        });
        match (self.line_start, self.line_end) {
            (Some(0), _) | (None, Some(_)) => return Err(ReviewError::InvalidLines),
            (Some(start), Some(end)) if end < start => return Err(ReviewError::InvalidLines),
            _ => {}
        }
        Ok(WorktreeReviewFinding {
            id,
            title: self.title.ok_or(ReviewError::InvalidText("title"))?,
            body: self.body.unwrap_or_default(),
            severity,
            kind,
            status: parsed(self.status)?.unwrap_or_default(),
            file_path: self.file_path,
            line_start: self.line_start,
            line_end: self.line_end,
            rule: self.rule,
            suggested_code: self.suggested_code,
            created_at: Some(self.created_at.unwrap_or(now)),
        })
    }
}

fn parsed<T: FromStr>(raw: Option<String>) -> Result<Option<T>, T::Err> {
    raw.as_deref().map(str::parse).transpose()
}

fn unknown(field: &'static str, value: &str) -> ReviewError {
    ReviewError::UnknownValue {
        field,
        value: clean_line(value, SHOWN_VALUE),
    }
}

impl FromStr for ReviewSeverity {
    type Err = ReviewError;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        match raw.trim().to_ascii_uppercase().as_str() {
            "P0" | "CRITICAL" | "SEV0" | "0" => Ok(Self::P0),
            "P1" | "HIGH" | "SEV1" | "1" => Ok(Self::P1),
            "P2" | "MEDIUM" | "MODERATE" | "SEV2" | "2" => Ok(Self::P2),
            "INFO" | "LOW" | "P3" | "SEV3" | "3" => Ok(Self::Info),
            _ => Err(unknown("severity", raw)),
        }
    }
}

impl FromStr for ReviewKind {
    type Err = ReviewError;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "review" => Ok(Self::Review),
            "security" => Ok(Self::Security),
            _ => Err(unknown("kind", raw)),
        }
    }
}

impl FromStr for ReviewStatus {
    type Err = ReviewError;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "open" => Ok(Self::Open),
            "resolved" => Ok(Self::Resolved),
            _ => Err(unknown("status", raw)),
        }
    }
}
