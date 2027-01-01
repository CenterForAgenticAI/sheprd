//! Host-side persistence and wire types for worktree-scoped agent review reports.
//!
//! Reports live under `<state>/sheprd/chats/worktree-reviews/<worktree-uuid>/<id>.json`,
//! one private atomic file per reviewer source (e.g. `code-review`, `security-review`),
//! so review agents (`sheprd-acp rail-mcp`) and CLI callers (`sheprd chat review`)
//! publish structured findings that every chat tab open in the same worktree merges
//! directly into its **Review issues** rail section alongside remote review services.

use std::{
    collections::HashSet,
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
    time::SystemTime,
};

use serde::{Deserialize, Serialize};

use crate::{
    rail::valid_id,
    worktree_rail::{resolve_worktree_root, worktree_dir},
};

/// Maximum distinct review reports kept per worktree (e.g. code review, security review).
pub const MAX_WORKTREE_REVIEW_REPORTS: usize = 8;
/// Maximum findings in a single agent review report.
pub const MAX_REVIEW_FINDINGS: usize = 64;
/// Maximum serialized JSON bytes accepted for one review report.
pub const MAX_REVIEW_REPORT_BYTES: usize = 64 * 1024;
/// Maximum serialized bytes read for one stored report file.
const MAX_STORED_BYTES: u64 = (MAX_REVIEW_REPORT_BYTES + 2048) as u64;
/// Maximum directory entries inspected when listing one worktree's reports.
const MAX_DIR_ENTRIES: usize = MAX_WORKTREE_REVIEW_REPORTS * 8;

const MAX_NAME_CHARS: usize = 64;
const MAX_TAG_CHARS: usize = 4;
const MAX_TITLE_CHARS: usize = 240;
const MAX_BODY_CHARS: usize = 2048;
const MAX_PATH_CHARS: usize = 512;
const MAX_RULE_CHARS: usize = 64;

/// Severity of an agent review finding, ordered most severe first.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "UPPERCASE")]
pub enum ReviewSeverity {
    /// Critical / release-blocking bug or vulnerability.
    P0,
    /// High-impact bug or security issue.
    P1,
    /// Moderate issue or hardening recommendation.
    P2,
    /// Low-severity or informational review note.
    #[default]
    Info,
}

impl ReviewSeverity {
    /// Parses a severity token (`P0`, `critical`, `high`, `medium`, `low`, `info`, etc.).
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_uppercase().as_str() {
            "P0" | "CRITICAL" | "SEV0" | "0" => Self::P0,
            "P1" | "HIGH" | "SEV1" | "1" => Self::P1,
            "P2" | "MEDIUM" | "MODERATE" | "SEV2" | "2" => Self::P2,
            _ => Self::Info,
        }
    }
}

/// Whether an agent finding is a security vulnerability or general code review issue.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReviewKind {
    Security,
    #[default]
    Review,
}

/// Resolution status of an agent review finding.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReviewStatus {
    #[default]
    Open,
    Resolved,
}

/// One structured finding reported by a review agent in a worktree.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorktreeReviewFinding {
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub body: String,
    #[serde(default)]
    pub severity: ReviewSeverity,
    #[serde(default)]
    pub kind: ReviewKind,
    #[serde(default)]
    pub status: ReviewStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_start: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_end: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggested_code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<i64>,
}

/// One reviewer source's worktree-scoped findings (e.g. `code-review`, `security-review`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorktreeReviewReport {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(default)]
    pub findings: Vec<WorktreeReviewFinding>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<i64>,
}

/// Why a [`WorktreeReviewReport`] was rejected.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum ReviewError {
    #[error("review id `{0}` must be 1..=64 ASCII letters, digits, `-`, or `_`")]
    InvalidId(String),
    #[error("review field `{0}` is empty, too long, or holds unsafe control characters")]
    InvalidText(&'static str),
    #[error("duplicate finding id `{0}` in review report")]
    DuplicateFindingId(String),
    #[error("review report has more than {MAX_REVIEW_FINDINGS} findings")]
    TooManyFindings,
    #[error("review report exceeds the {MAX_REVIEW_REPORT_BYTES}-byte limit")]
    TooLarge,
}

/// Why a worktree review store operation failed.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error(transparent)]
    Invalid(#[from] ReviewError),
    #[error("the worktree already keeps {MAX_WORKTREE_REVIEW_REPORTS} review reports")]
    Limit,
    #[error("no state directory is available for worktree reviews")]
    NoDir,
    #[error("failed to read or write worktree review state: {0}")]
    Io(#[from] io::Error),
    #[error("failed to encode worktree review report: {0}")]
    Json(#[from] serde_json::Error),
}

pub type StoreResult<T, E = StoreError> = Result<T, E>;

impl WorktreeReviewReport {
    /// Short 1–4 character tag for compact multi-source rows (`RA`, `SR`, etc.).
    pub fn short_tag(&self) -> String {
        if let Some(tag) = self.tag.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            return tag.chars().take(MAX_TAG_CHARS).collect();
        }
        let words: Vec<&str> = self
            .name
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .collect();
        if words.len() >= 2 {
            words
                .iter()
                .take(2)
                .filter_map(|w| w.chars().next())
                .flat_map(char::to_uppercase)
                .collect()
        } else {
            self.name
                .chars()
                .filter(|c| c.is_alphanumeric())
                .take(2)
                .flat_map(char::to_uppercase)
                .collect::<String>()
        }
    }

    /// Strips forbidden control and bidi characters and caps text fields to
    /// safe lengths before validation.
    pub fn sanitize(&mut self) {
        self.name = clean_line(&self.name, MAX_NAME_CHARS);
        self.tag = self
            .tag
            .as_deref()
            .map(|t| clean_line(t, MAX_TAG_CHARS))
            .filter(|t| !t.is_empty());
        self.summary = self
            .summary
            .as_deref()
            .map(|s| clean_line(s, MAX_TITLE_CHARS))
            .filter(|s| !s.is_empty());
        for finding in &mut self.findings {
            finding.sanitize();
        }
    }

    /// Checks strict identifier, character, count, and byte-size invariants.
    pub fn validate(&self) -> Result<(), ReviewError> {
        if !valid_id(&self.id) {
            return Err(ReviewError::InvalidId(self.id.clone()));
        }
        check_single_line(&self.name, MAX_NAME_CHARS, true, "name")?;
        if let Some(tag) = &self.tag {
            check_single_line(tag, MAX_TAG_CHARS, true, "tag")?;
        }
        if let Some(summary) = &self.summary {
            check_single_line(summary, MAX_TITLE_CHARS, true, "summary")?;
        }
        if self.findings.len() > MAX_REVIEW_FINDINGS {
            return Err(ReviewError::TooManyFindings);
        }
        let mut seen = HashSet::with_capacity(self.findings.len());
        for finding in &self.findings {
            finding.validate()?;
            if !seen.insert(finding.id.as_str()) {
                return Err(ReviewError::DuplicateFindingId(finding.id.clone()));
            }
        }
        let bytes = serde_json::to_vec(self).map_err(|_| ReviewError::TooLarge)?;
        if bytes.len() > MAX_REVIEW_REPORT_BYTES {
            return Err(ReviewError::TooLarge);
        }
        Ok(())
    }
}

impl WorktreeReviewFinding {
    pub fn sanitize(&mut self) {
        self.title = clean_line(&self.title, MAX_TITLE_CHARS);
        self.body = clean_multiline(&self.body, MAX_BODY_CHARS);
        self.file_path = self
            .file_path
            .as_deref()
            .map(|p| clean_line(p, MAX_PATH_CHARS))
            .filter(|p| !p.is_empty());
        if let (Some(start), Some(end)) = (self.line_start, self.line_end)
            && end < start
        {
            self.line_end = Some(start);
        }
        self.rule = self
            .rule
            .as_deref()
            .map(|r| clean_line(r, MAX_RULE_CHARS))
            .filter(|r| !r.is_empty());
        self.suggested_code = self
            .suggested_code
            .as_deref()
            .map(|c| clean_multiline(c, MAX_BODY_CHARS))
            .filter(|c| !c.is_empty());
    }

    pub fn validate(&self) -> Result<(), ReviewError> {
        if !valid_id(&self.id) {
            return Err(ReviewError::InvalidId(self.id.clone()));
        }
        check_single_line(&self.title, MAX_TITLE_CHARS, true, "title")?;
        check_multiline(&self.body, MAX_BODY_CHARS, "body")?;
        if let Some(path) = &self.file_path {
            check_single_line(path, MAX_PATH_CHARS, true, "file_path")?;
        }
        if let Some(rule) = &self.rule {
            check_single_line(rule, MAX_RULE_CHARS, true, "rule")?;
        }
        if let Some(code) = &self.suggested_code {
            check_multiline(code, MAX_BODY_CHARS, "suggested_code")?;
        }
        Ok(())
    }
}

fn is_forbidden_char(ch: char) -> bool {
    ch.is_control()
        || matches!(
            ch,
            '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{200E}' | '\u{200F}' | '\u{061C}'
        )
}

fn check_single_line(
    text: &str,
    max_chars: usize,
    required: bool,
    field: &'static str,
) -> Result<(), ReviewError> {
    let trimmed = text.trim();
    if required && trimmed.is_empty() {
        return Err(ReviewError::InvalidText(field));
    }
    if text.chars().count() > max_chars || text.chars().any(is_forbidden_char) {
        return Err(ReviewError::InvalidText(field));
    }
    Ok(())
}

fn check_multiline(text: &str, max_chars: usize, field: &'static str) -> Result<(), ReviewError> {
    if text.chars().count() > max_chars
        || text
            .chars()
            .any(|ch| ch != '\n' && ch != '\t' && is_forbidden_char(ch))
    {
        return Err(ReviewError::InvalidText(field));
    }
    Ok(())
}

fn clean_line(raw: &str, max_chars: usize) -> String {
    let mut out = String::with_capacity(raw.len().min(max_chars));
    let mut last_space = true;
    for ch in raw.chars() {
        if ch.is_whitespace() {
            if !last_space && out.chars().count() < max_chars {
                out.push(' ');
                last_space = true;
            }
            continue;
        }
        if is_forbidden_char(ch) {
            continue;
        }
        if out.chars().count() >= max_chars {
            break;
        }
        out.push(ch);
        last_space = false;
    }
    while out.ends_with(' ') {
        out.pop();
    }
    out
}

fn clean_multiline(raw: &str, max_chars: usize) -> String {
    let mut out = String::with_capacity(raw.len().min(max_chars));
    for ch in raw.chars() {
        if ch != '\n' && ch != '\t' && is_forbidden_char(ch) {
            continue;
        }
        if out.chars().count() >= max_chars {
            break;
        }
        out.push(ch);
    }
    out.trim().to_owned()
}

/// Change-detection snapshot of one worktree's reviews directory.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Fingerprint {
    entries: Vec<EntryStamp>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct EntryStamp {
    name: OsString,
    len: u64,
    modified: Option<SystemTime>,
    #[cfg(unix)]
    ino: u64,
    #[cfg(not(unix))]
    hash: u64,
}

/// The reviews directory beside a worktree-rail directory (`.../chats/worktree-reviews`).
pub fn dir_beside(worktree_rail_dir: &Path) -> PathBuf {
    worktree_rail_dir
        .parent()
        .map_or_else(|| worktree_rail_dir.to_path_buf(), Path::to_path_buf)
        .join("worktree-reviews")
}

/// The private directory holding per-worktree review reports on this host.
pub fn worktree_reviews_dir() -> Option<PathBuf> {
    worktree_reviews_dir_with(|name| std::env::var_os(name))
}

/// [`worktree_reviews_dir`] with the environment supplied, for tests.
pub fn worktree_reviews_dir_with(var: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    Some(dir_beside(&crate::worktree_rail::worktree_rail_dir_with(
        var,
    )?))
}

fn report_path(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!("{id}.json"))
}

fn lock_worktree_dir(dir: &Path) -> StoreResult<fs::File> {
    Ok(crate::private::lock_in(dir, ".lock")?)
}

/// Reads a lightweight metadata fingerprint of `worktree_root`'s reports.
pub fn fingerprint_in(base: &Path, worktree_root: &Path) -> Fingerprint {
    let dir = worktree_dir(base, worktree_root);
    let Ok(read_dir) = fs::read_dir(&dir) else {
        return Fingerprint::default();
    };
    let mut entries = Vec::new();
    for entry in read_dir.flatten().take(MAX_DIR_ENTRIES) {
        let name = entry.file_name();
        if !name.to_string_lossy().ends_with(".json") {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        #[cfg(unix)]
        let ino = {
            use std::os::unix::fs::MetadataExt as _;
            meta.ino()
        };
        #[cfg(not(unix))]
        let hash = {
            use std::hash::{DefaultHasher, Hash as _, Hasher as _};
            let mut hasher = DefaultHasher::new();
            crate::private::read_up_to(&entry.path(), MAX_STORED_BYTES)
                .unwrap_or_default()
                .hash(&mut hasher);
            hasher.finish()
        };
        entries.push(EntryStamp {
            name,
            len: meta.len(),
            modified: meta.modified().ok(),
            #[cfg(unix)]
            ino,
            #[cfg(not(unix))]
            hash,
        });
    }
    entries.sort_by(|a, b| a.name.cmp(&b.name));
    Fingerprint { entries }
}

/// Lists all valid worktree review reports stored for `worktree_root` under `base`,
/// sorted deterministically by report id.
pub fn list_in(base: &Path, worktree_root: &Path) -> StoreResult<Vec<WorktreeReviewReport>> {
    let dir = worktree_dir(base, worktree_root);
    let read_dir = match fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.into()),
    };
    let mut reports = Vec::new();
    for entry in read_dir.flatten().take(MAX_DIR_ENTRIES) {
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
            continue;
        }
        let Ok(bytes) = crate::private::read_up_to(&path, MAX_STORED_BYTES) else {
            continue;
        };
        if bytes.len() as u64 > MAX_STORED_BYTES {
            continue;
        }
        let Ok(parsed) = serde_json::from_slice::<WorktreeReviewReport>(&bytes) else {
            continue;
        };
        if parsed.validate().is_err() {
            continue;
        }
        if reports
            .iter()
            .any(|existing: &WorktreeReviewReport| existing.id == parsed.id)
        {
            continue;
        }
        reports.push(parsed);
    }
    reports.sort_by(|a, b| a.id.cmp(&b.id));
    reports.truncate(MAX_WORKTREE_REVIEW_REPORTS);
    Ok(reports)
}

/// Inserts or replaces `report` for `worktree_root` under `base`.
pub fn upsert_in(
    base: &Path,
    worktree_root: &Path,
    report: &WorktreeReviewReport,
) -> StoreResult<()> {
    report.validate()?;
    let bytes = serde_json::to_vec(report)?;
    if bytes.len() as u64 > MAX_STORED_BYTES {
        return Err(StoreError::Invalid(ReviewError::TooLarge));
    }
    let dir = worktree_dir(base, worktree_root);
    let _lock = lock_worktree_dir(&dir)?;
    let path = report_path(&dir, &report.id);
    if !path.exists() {
        let existing = list_in(base, worktree_root)?;
        if existing.len() >= MAX_WORKTREE_REVIEW_REPORTS {
            return Err(StoreError::Limit);
        }
    }
    crate::private::write(&dir, &path, &bytes)?;
    Ok(())
}

/// Updates `finding_id`'s status in `report_id` for `worktree_root` under `base`.
/// Returns `Ok(true)` when a matching finding was found and updated.
pub fn set_finding_status_in(
    base: &Path,
    worktree_root: &Path,
    report_id: &str,
    finding_id: &str,
    status: ReviewStatus,
    updated_at: Option<i64>,
) -> StoreResult<bool> {
    if !valid_id(report_id) {
        return Err(StoreError::Invalid(ReviewError::InvalidId(
            report_id.to_owned(),
        )));
    }
    if !valid_id(finding_id) {
        return Err(StoreError::Invalid(ReviewError::InvalidId(
            finding_id.to_owned(),
        )));
    }
    let dir = worktree_dir(base, worktree_root);
    if !dir.exists() {
        return Ok(false);
    }
    let _lock = lock_worktree_dir(&dir)?;
    let path = report_path(&dir, report_id);
    let bytes = match crate::private::read_up_to(&path, MAX_STORED_BYTES) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error.into()),
    };
    let mut report: WorktreeReviewReport = serde_json::from_slice(&bytes)?;
    let Some(finding) = report.findings.iter_mut().find(|f| f.id == finding_id) else {
        return Ok(false);
    };
    finding.status = status;
    if updated_at.is_some() {
        report.updated_at = updated_at;
    }
    report.validate()?;
    let encoded = serde_json::to_vec(&report)?;
    crate::private::write(&dir, &path, &encoded)?;
    Ok(true)
}

/// Removes the review report with `report_id` from `worktree_root` under `base`.
/// Returns `Ok(true)` if a file was removed.
pub fn remove_in(base: &Path, worktree_root: &Path, report_id: &str) -> StoreResult<bool> {
    if !valid_id(report_id) {
        return Err(StoreError::Invalid(ReviewError::InvalidId(
            report_id.to_owned(),
        )));
    }
    let dir = worktree_dir(base, worktree_root);
    if !dir.exists() {
        return Ok(false);
    }
    let _lock = lock_worktree_dir(&dir)?;
    let path = report_path(&dir, report_id);
    match fs::remove_file(&path) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.into()),
    }
}

/// Lists worktree review reports using the default host state directory.
pub fn list(path: &Path) -> StoreResult<Vec<WorktreeReviewReport>> {
    let base = worktree_reviews_dir().ok_or(StoreError::NoDir)?;
    let root = resolve_worktree_root(path);
    list_in(&base, &root)
}

/// Upserts a worktree review report using the default host state directory.
pub fn upsert(path: &Path, report: &WorktreeReviewReport) -> StoreResult<()> {
    let base = worktree_reviews_dir().ok_or(StoreError::NoDir)?;
    let root = resolve_worktree_root(path);
    upsert_in(&base, &root, report)
}

/// Updates one finding's status using the default host state directory.
pub fn set_finding_status(
    path: &Path,
    report_id: &str,
    finding_id: &str,
    status: ReviewStatus,
    updated_at: Option<i64>,
) -> StoreResult<bool> {
    let base = worktree_reviews_dir().ok_or(StoreError::NoDir)?;
    let root = resolve_worktree_root(path);
    set_finding_status_in(&base, &root, report_id, finding_id, status, updated_at)
}

/// Removes a worktree review report using the default host state directory.
pub fn remove(path: &Path, report_id: &str) -> StoreResult<bool> {
    let base = worktree_reviews_dir().ok_or(StoreError::NoDir)?;
    let root = resolve_worktree_root(path);
    remove_in(&base, &root, report_id)
}
