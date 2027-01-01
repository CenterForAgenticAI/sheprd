//! `chat review`: worktree-scoped agent review reports merged into Review
//! issues across every chat tab in a worktree. Works over a chat's attach
//! socket or directly in a worktree directory with no app running.

use super::Output;
use crate::{
    chat::{
        pull_requests::{Error, Result},
        rail_target, review_cli,
    },
    cli::control::{ChatReviewCommand, ReviewTarget},
};
use sheprd_chat_protocol::{
    ReviewError, ReviewKind, ReviewSeverity, ReviewStatus, WorktreeReviewFinding,
    WorktreeReviewReport, rail::valid_id, worktree_reviews::MAX_REVIEW_REPORT_BYTES,
};
use std::{
    io::Read,
    path::{Path, PathBuf},
};

enum Place {
    Chat(PathBuf),
    Dir(PathBuf),
}

impl Place {
    fn of(target: ReviewTarget) -> Result<Self> {
        let ReviewTarget { pane, cwd } = target;
        if let Some(cwd) = cwd {
            return Ok(Self::Dir(cwd.into()));
        }
        match rail_target::resolve(pane.as_deref()) {
            Ok(chat) => Ok(Self::Chat(chat)),
            Err(_) if pane.is_none() => Ok(Self::Dir(std::env::current_dir()?)),
            Err(error) => Err(error),
        }
    }
}

pub(super) fn review(command: ChatReviewCommand) -> crate::Result<Output> {
    match command {
        ChatReviewCommand::List { target } => list(&Place::of(target)?),
        ChatReviewCommand::Publish { source, target } => {
            let report = parse_report(&read(source)?)?;
            publish(&Place::of(target)?, report)
        }
        ChatReviewCommand::Resolve {
            report_id,
            finding_id,
            status,
            target,
        } => resolve(&Place::of(target)?, &report_id, &finding_id, status),
        ChatReviewCommand::Clear { id, target } => clear(&Place::of(target)?, id.as_deref()),
    }
}

fn list(place: &Place) -> crate::Result<Output> {
    let reports = match place {
        Place::Chat(chat) => review_cli::list_over_chat(chat)?,
        Place::Dir(dir) => review_cli::list_dir(dir)?,
    };
    let json = serde_json::json!({ "reports": reports });
    if reports.is_empty() {
        return Ok(Output::data("No agent review reports for this worktree", &json)?.nothing());
    }
    let lines: Vec<String> = reports
        .iter()
        .map(|report| {
            let open = report
                .findings
                .iter()
                .filter(|f| f.status == ReviewStatus::Open)
                .count();
            let resolved = report.findings.len().saturating_sub(open);
            format!(
                "{}  {}  ({open} open, {resolved} resolved)",
                report.id, report.name
            )
        })
        .collect();
    Output::data(lines.join("\n"), &json)
}

fn publish(place: &Place, report: WorktreeReviewReport) -> crate::Result<Output> {
    let stored = match place {
        Place::Chat(chat) => review_cli::publish_over_chat(chat, report)?,
        Place::Dir(dir) => review_cli::publish_dir(folder(dir)?, report)?,
    };
    let open = stored
        .findings
        .iter()
        .filter(|f| f.status == ReviewStatus::Open)
        .count();
    Output::data(
        format!(
            "Published {} ({open} open, {} total) to Review issues",
            stored.name,
            stored.findings.len()
        ),
        &serde_json::json!({ "published": true, "report": stored }),
    )
}

fn resolve(
    place: &Place,
    report_id: &str,
    finding_id: &str,
    status: ReviewStatus,
) -> crate::Result<Output> {
    match place {
        Place::Chat(chat) => review_cli::set_status_over_chat(chat, report_id, finding_id, status)?,
        Place::Dir(dir) => {
            if !review_cli::set_status_dir(dir, report_id, finding_id, status)? {
                return Err(Error::NoReviewFinding {
                    report_id: report_id.to_owned(),
                    finding_id: finding_id.to_owned(),
                }
                .into());
            }
        }
    }
    let state = match status {
        ReviewStatus::Resolved => "resolved",
        ReviewStatus::Open => "open",
    };
    Output::data(
        format!("Marked review finding `{report_id}:{finding_id}` as {state}"),
        &serde_json::json!({
            "updated": true,
            "report_id": report_id,
            "finding_id": finding_id,
            "status": status,
        }),
    )
}

fn clear(place: &Place, id: Option<&str>) -> crate::Result<Output> {
    let cleared: Vec<String> = match id {
        Some(id) => {
            match place {
                Place::Chat(chat) => review_cli::clear_over_chat(chat, id)?,
                Place::Dir(dir) => {
                    review_cli::clear_dir(dir, id)?;
                }
            }
            vec![id.to_owned()]
        }
        None => {
            let reports = match place {
                Place::Chat(chat) => review_cli::list_over_chat(chat)?,
                Place::Dir(dir) => review_cli::list_dir(dir)?,
            };
            let mut removed = Vec::with_capacity(reports.len());
            for report in reports {
                match place {
                    Place::Chat(chat) => review_cli::clear_over_chat(chat, &report.id)?,
                    Place::Dir(dir) => {
                        review_cli::clear_dir(dir, &report.id)?;
                    }
                }
                removed.push(report.id);
            }
            removed
        }
    };
    if cleared.is_empty() {
        return Ok(Output::data(
            "No agent review reports to clear",
            &serde_json::json!({ "cleared": [] }),
        )?
        .nothing());
    }
    Output::data(
        format!("Cleared worktree review report(s): {}", cleared.join(", ")),
        &serde_json::json!({ "cleared": cleared }),
    )
}

fn folder(dir: &Path) -> Result<&Path> {
    let open = |source| Error::Open {
        path: dir.display().to_string(),
        source,
    };
    if std::fs::metadata(dir).map_err(open)?.is_dir() {
        Ok(dir)
    } else {
        Err(open(std::io::ErrorKind::NotADirectory.into()))
    }
}

fn read(source: String) -> Result<Vec<u8>> {
    let bounded = |path: &str, reader: std::io::Result<Box<dyn Read>>| {
        let mut bytes = Vec::new();
        reader
            .and_then(|reader| {
                reader
                    .take(MAX_REVIEW_REPORT_BYTES as u64 + 1)
                    .read_to_end(&mut bytes)
            })
            .map_err(|source| Error::Open {
                path: path.to_owned(),
                source,
            })?;
        Ok(bytes)
    };
    if source == "-" {
        bounded("-", Ok(Box::new(std::io::stdin())))
    } else if let Some(path) = source.strip_prefix('@') {
        bounded(
            path,
            std::fs::File::open(path).map(|file| Box::new(file) as Box<dyn Read>),
        )
    } else {
        Ok(source.into_bytes())
    }
}

/// Parses either a full [`WorktreeReviewReport`] JSON document or the shorthand
/// MCP format (`{"findings":[...]}` with optional `id`, `name`, `tag`, `summary`,
/// and flexible `severity` strings like `"critical"`/`"high"`).
pub(crate) fn parse_report(json: &[u8]) -> Result<WorktreeReviewReport> {
    if json.len() > MAX_REVIEW_REPORT_BYTES {
        return Err(Error::Review(ReviewError::TooLarge));
    }
    let value: serde_json::Value = serde_json::from_slice(json).map_err(Error::ReviewJson)?;
    let obj = value
        .as_object()
        .ok_or_else(|| Error::Review(ReviewError::InvalidText("report")))?;
    let id = obj
        .get("id")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("code-review")
        .to_owned();
    if !valid_id(&id) {
        return Err(Error::Review(ReviewError::InvalidId(id)));
    }
    let default_security = id.to_ascii_lowercase().contains("security");
    let name = obj
        .get("name")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(if default_security {
            "Security review"
        } else {
            "Review agent"
        })
        .to_owned();
    let tag = obj
        .get("tag")
        .and_then(serde_json::Value::as_str)
        .map(ToOwned::to_owned);
    let summary = obj
        .get("summary")
        .and_then(serde_json::Value::as_str)
        .map(ToOwned::to_owned);
    let items = obj
        .get("findings")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| Error::Review(ReviewError::InvalidText("findings")))?;
    let mut findings = Vec::with_capacity(items.len());
    for (idx, item) in items.iter().enumerate() {
        let map = item
            .as_object()
            .ok_or_else(|| Error::Review(ReviewError::InvalidText("finding")))?;
        let fid = map
            .get("id")
            .and_then(serde_json::Value::as_str)
            .filter(|s| valid_id(s))
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| format!("f-{}", idx + 1));
        let title = map
            .get("title")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .to_owned();
        let kind = match map.get("kind").and_then(serde_json::Value::as_str) {
            Some(raw) if raw.eq_ignore_ascii_case("security") => ReviewKind::Security,
            Some(raw) if raw.eq_ignore_ascii_case("review") => ReviewKind::Review,
            None if default_security => ReviewKind::Security,
            _ => ReviewKind::Review,
        };
        let severity = map
            .get("severity")
            .and_then(serde_json::Value::as_str)
            .map(ReviewSeverity::parse)
            .unwrap_or(if matches!(kind, ReviewKind::Security) {
                ReviewSeverity::P1
            } else {
                ReviewSeverity::Info
            });
        let status = match map.get("status").and_then(serde_json::Value::as_str) {
            Some(raw) if raw.eq_ignore_ascii_case("resolved") => ReviewStatus::Resolved,
            _ => ReviewStatus::Open,
        };
        let file_path = ["file_path", "file", "path"]
            .iter()
            .find_map(|k| map.get(*k).and_then(serde_json::Value::as_str))
            .map(ToOwned::to_owned);
        let line_start = ["line_start", "line"]
            .iter()
            .find_map(|k| map.get(*k).and_then(serde_json::Value::as_u64))
            .and_then(|n| u32::try_from(n).ok())
            .filter(|&n| n > 0);
        let line_end = map
            .get("line_end")
            .and_then(serde_json::Value::as_u64)
            .and_then(|n| u32::try_from(n).ok())
            .filter(|&n| n > 0);
        let rule = map
            .get("rule")
            .and_then(serde_json::Value::as_str)
            .map(ToOwned::to_owned);
        let body = map
            .get("body")
            .or_else(|| map.get("description"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .to_owned();
        let suggested_code = map
            .get("suggested_code")
            .and_then(serde_json::Value::as_str)
            .map(ToOwned::to_owned);
        findings.push(WorktreeReviewFinding {
            id: fid,
            title,
            body,
            severity,
            kind,
            status,
            file_path,
            line_start,
            line_end,
            rule,
            suggested_code,
            created_at: None,
        });
    }
    let mut report = WorktreeReviewReport {
        id,
        name,
        tag,
        summary,
        findings,
        updated_at: obj.get("updated_at").and_then(serde_json::Value::as_i64),
    };
    report.sanitize();
    report.validate()?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_dir_returns_not_found_for_missing_report_or_finding() {
        let dir = tempfile::tempdir().expect("tempdir");
        let Err(err) = resolve(
            &Place::Dir(dir.path().to_path_buf()),
            "code-review",
            "missing-id",
            ReviewStatus::Resolved,
        ) else {
            panic!("missing finding must fail");
        };
        assert!(matches!(
            err,
            crate::Error::ChatPullRequests(Error::NoReviewFinding {
                ref report_id,
                ref finding_id,
            }) if report_id == "code-review" && finding_id == "missing-id"
        ));
    }
}
