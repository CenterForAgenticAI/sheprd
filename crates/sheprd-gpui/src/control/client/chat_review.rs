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
    ReviewError, ReviewReportInput, ReviewStatus, WorktreeReviewReport,
    worktree_reviews::MAX_REVIEW_REPORT_BYTES,
};
use std::{io::Read, path::PathBuf};

enum Place {
    Chat(PathBuf),
    Dir(PathBuf),
}

impl Place {
    fn of(target: ReviewTarget) -> Result<Self> {
        let ReviewTarget { pane, cwd } = target;
        if let Some(cwd) = cwd {
            return Ok(Self::Dir(folder(cwd.into())?));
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

fn reports(place: &Place) -> Result<Vec<WorktreeReviewReport>> {
    match place {
        Place::Chat(chat) => review_cli::list_over_chat(chat),
        Place::Dir(dir) => review_cli::list_dir(dir),
    }
}

fn list(place: &Place) -> crate::Result<Output> {
    let reports = reports(place)?;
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
        Place::Dir(dir) => review_cli::publish_dir(dir, report)?,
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
    let kept = reports(place)?.into_iter().map(|report| report.id);
    let ids: Vec<String> = match id {
        Some(id) => {
            let found: Vec<_> = kept.filter(|kept| kept == id).collect();
            if found.is_empty() {
                return Err(Error::NoReviewReport(id.to_owned()).into());
            }
            found
        }
        None => kept.collect(),
    };
    for id in &ids {
        match place {
            Place::Chat(chat) => review_cli::clear_over_chat(chat, id)?,
            // One another chat cleared meanwhile is gone all the same.
            Place::Dir(dir) => {
                review_cli::clear_dir(dir, id)?;
            }
        }
    }
    let json = serde_json::json!({ "cleared": ids });
    if ids.is_empty() {
        return Ok(Output::data("No agent review reports to clear", &json)?.nothing());
    }
    Output::data(
        format!("Cleared worktree review report(s): {}", ids.join(", ")),
        &json,
    )
}

/// `dir`, which must exist: a mistyped one would pass for a worktree without
/// reports.
fn folder(dir: PathBuf) -> Result<PathBuf> {
    let open = |source| Error::Open {
        path: dir.display().to_string(),
        source,
    };
    if std::fs::metadata(&dir).map_err(open)?.is_dir() {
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

/// Parses a report as its author writes it, or as `list --json` prints it.
fn parse_report(json: &[u8]) -> Result<WorktreeReviewReport> {
    if json.len() > MAX_REVIEW_REPORT_BYTES {
        return Err(Error::Review(ReviewError::TooLarge));
    }
    let input: ReviewReportInput = serde_json::from_slice(json).map_err(Error::ReviewJson)?;
    Ok(input.into_report(review_cli::unix_now())?)
}

#[cfg(test)]
#[allow(clippy::expect_used)]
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

    #[test]
    fn clearing_a_report_that_is_not_there_fails() {
        let dir = tempfile::tempdir().expect("tempdir");
        let place = Place::Dir(dir.path().to_path_buf());
        let Err(error) = clear(&place, Some("code-reveiw")) else {
            panic!("a mistyped report id must fail");
        };
        assert!(matches!(
            error,
            crate::Error::ChatPullRequests(Error::NoReviewReport(ref id)) if id == "code-reveiw"
        ));
        assert!(
            clear(&place, None).is_ok(),
            "--all clears whatever there is"
        );
    }

    #[test]
    fn a_folder_that_is_not_there_is_named() {
        let dir = tempfile::tempdir().expect("tempdir");
        let missing = dir.path().join("typo").display().to_string();
        let target = ReviewTarget {
            pane: None,
            cwd: Some(missing.clone()),
        };
        let error = review(ChatReviewCommand::List { target }).err();
        assert!(matches!(
            error,
            Some(crate::Error::ChatPullRequests(Error::Open { path, .. })) if path == missing
        ));
    }
}
