//! Worktree-scoped agent review tools for `sheprd-rail` MCP: publish structured
//! code or security review findings directly into the unified **Review issues**
//! section of the right sidebar across every chat tab in this worktree.

use crate::rail_mcp::{RailHandler, send_command, unix_now};
use serde_json::{Map, Value, json};
use sheprd_chat_protocol::{
    Command, MAX_REVIEW_FINDINGS, MAX_WORKTREE_REVIEW_REPORTS, ReviewKind, ReviewSeverity,
    ReviewStatus, WorktreeReviewFinding, WorktreeReviewReport, rail::valid_id,
};
use sheprd_mcp::{Annotations, Tool, ToolResult};

pub(super) const PUBLISH: &str = "review_publish";
pub(super) const RESOLVE: &str = "review_resolve";
pub(super) const CLEAR: &str = "review_clear";

const DEFAULT_REPORT_ID: &str = "code-review";

pub(super) fn tools() -> Vec<Tool> {
    let write = Some(Annotations {
        read_only_hint: false,
        destructive_hint: false,
        idempotent_hint: true,
        open_world_hint: false,
    });
    vec![
        Tool {
            name: PUBLISH.to_owned(),
            title: Some("Publish code review findings to Review issues".to_owned()),
            description: format!(
                "Publish or replace a worktree-scoped code or security review report in the \
                 unified Review issues section of the right sidebar (shared across every chat tab \
                 in this worktree, merged alongside connected review services like Greptile; up \
                 to {MAX_WORKTREE_REVIEW_REPORTS} reports and {MAX_REVIEW_FINDINGS} findings per \
                 report). Use `id: \"code-review\"` for general code review or \
                 `id: \"security-review\"` for security audits so they coexist. Pass an empty \
                 `findings` array when the review is clean."
            ),
            input_schema: publish_schema(),
            annotations: write.clone(),
        },
        Tool {
            name: RESOLVE.to_owned(),
            title: Some("Mark a review finding resolved or open".to_owned()),
            description: "Mark one finding in a published agent review report as `resolved` (or \
                          reopen it as `open`), updating the Review issues sidebar across all \
                          tabs in this worktree."
                .to_owned(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "report_id": {
                        "type": "string",
                        "minLength": 1,
                        "maxLength": 64,
                        "default": DEFAULT_REPORT_ID,
                        "description": "Report id (e.g. `code-review` or `security-review`)."
                    },
                    "finding_id": {
                        "type": "string",
                        "minLength": 1,
                        "maxLength": 64,
                        "description": "The finding's `id` within the report."
                    },
                    "status": {
                        "type": "string",
                        "enum": ["resolved", "open"],
                        "default": "resolved"
                    }
                },
                "required": ["finding_id"]
            }),
            annotations: write.clone(),
        },
        Tool {
            name: CLEAR.to_owned(),
            title: Some("Clear an agent review report".to_owned()),
            description: "Remove a previously published agent review report from the worktree's \
                          Review issues section by `id` (defaults to `code-review`)."
                .to_owned(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "id": {
                        "type": "string",
                        "minLength": 1,
                        "maxLength": 64,
                        "default": DEFAULT_REPORT_ID
                    }
                }
            }),
            annotations: write,
        },
    ]
}

fn publish_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "id": {
                "type": "string",
                "minLength": 1,
                "maxLength": 64,
                "default": DEFAULT_REPORT_ID,
                "description": "Stable reviewer source id (e.g. `code-review` or `security-review`)."
            },
            "name": {
                "type": "string",
                "minLength": 1,
                "maxLength": 64,
                "description": "Display name shown in tooltips and footer (e.g. `Review agent`, `Security review`)."
            },
            "tag": {
                "type": "string",
                "minLength": 1,
                "maxLength": 4,
                "description": "Optional 1–4 character source tag when multiple reviewers report (e.g. `RA`, `SR`)."
            },
            "summary": {
                "type": "string",
                "maxLength": 240,
                "description": "Optional short verdict or summary."
            },
            "findings": {
                "type": "array",
                "maxItems": MAX_REVIEW_FINDINGS,
                "items": {
                    "type": "object",
                    "properties": {
                        "id": { "type": "string", "minLength": 1, "maxLength": 64 },
                        "title": { "type": "string", "minLength": 1, "maxLength": 240 },
                        "severity": {
                            "type": "string",
                            "enum": ["P0", "P1", "P2", "Info", "critical", "high", "medium", "low", "info"],
                            "default": "Info",
                            "description": "Critical->P0, High->P1, Medium->P2, Low->Info."
                        },
                        "kind": {
                            "type": "string",
                            "enum": ["review", "security"],
                            "default": "review"
                        },
                        "status": {
                            "type": "string",
                            "enum": ["open", "resolved"],
                            "default": "open"
                        },
                        "file_path": { "type": "string", "maxLength": 512 },
                        "line_start": { "type": "integer", "minimum": 1 },
                        "line_end": { "type": "integer", "minimum": 1 },
                        "rule": { "type": "string", "maxLength": 64 },
                        "body": { "type": "string", "maxLength": 2048 },
                        "suggested_code": { "type": "string", "maxLength": 2048 }
                    },
                    "required": ["title"]
                }
            }
        },
        "required": ["findings"]
    })
}

impl RailHandler {
    pub(super) fn publish_review(&self, args: &Map<String, Value>) -> ToolResult {
        let report = match parse_report(args) {
            Ok(report) => report,
            Err(error) => return ToolResult::error(error),
        };
        let id = report.id.clone();
        let name = report.name.clone();
        let open_count = report
            .findings
            .iter()
            .filter(|f| f.status == ReviewStatus::Open)
            .count();
        let total = report.findings.len();
        let command = Command::UpsertWorktreeReview {
            report: Box::new(report),
        };
        match send_command(&self.address, command) {
            Ok(()) => ToolResult::text(format!(
                "Published worktree review `{id}` ({name}): {open_count} open, {total} total \
                 finding(s) in Review issues."
            )),
            Err(error) => ToolResult::error(error),
        }
    }

    pub(super) fn resolve_review(&self, args: &Map<String, Value>) -> ToolResult {
        let report_id = args
            .get("report_id")
            .or_else(|| args.get("id"))
            .and_then(Value::as_str)
            .unwrap_or(DEFAULT_REPORT_ID);
        if !valid_id(report_id) {
            return ToolResult::error("Give a valid `report_id`.");
        }
        let Some(finding_id) = args
            .get("finding_id")
            .and_then(Value::as_str)
            .filter(|id| valid_id(id))
        else {
            return ToolResult::error("Give a valid `finding_id`.");
        };
        let status = match args.get("status").and_then(Value::as_str) {
            None | Some("resolved") => ReviewStatus::Resolved,
            Some("open") => ReviewStatus::Open,
            Some(_) => {
                return ToolResult::error("Invalid `status`: expected `resolved` or `open`.");
            }
        };
        let command = Command::SetWorktreeReviewStatus {
            report_id: report_id.to_owned(),
            finding_id: finding_id.to_owned(),
            status,
        };
        match send_command(&self.address, command) {
            Ok(()) => {
                let state = match status {
                    ReviewStatus::Resolved => "resolved",
                    ReviewStatus::Open => "open",
                };
                ToolResult::text(format!(
                    "Marked review finding `{report_id}:{finding_id}` as {state}."
                ))
            }
            Err(error) => ToolResult::error(error),
        }
    }

    pub(super) fn clear_review(&self, args: &Map<String, Value>) -> ToolResult {
        let id = args
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or(DEFAULT_REPORT_ID);
        if !valid_id(id) {
            return ToolResult::error("Give a valid review report `id`.");
        }
        let command = Command::RemoveWorktreeReview { id: id.to_owned() };
        match send_command(&self.address, command) {
            Ok(()) => ToolResult::text(format!("Cleared worktree review report `{id}`.")),
            Err(error) => ToolResult::error(error),
        }
    }
}

pub(crate) fn parse_report(args: &Map<String, Value>) -> Result<WorktreeReviewReport, String> {
    let id = args
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or(DEFAULT_REPORT_ID)
        .to_owned();
    if !valid_id(&id) {
        return Err(format!("Invalid review report `id`: `{id}`."));
    }
    let default_security = id.to_ascii_lowercase().contains("security");
    let default_name = if default_security {
        "Security review"
    } else {
        "Review agent"
    };
    let name = args
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(default_name)
        .to_owned();
    let tag = args
        .get("tag")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);
    let summary = args
        .get("summary")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);
    let items = args
        .get("findings")
        .and_then(Value::as_array)
        .ok_or_else(|| "Missing `findings` array.".to_owned())?;
    let now = unix_now();
    let mut findings = Vec::with_capacity(items.len());
    for (idx, item) in items.iter().enumerate() {
        let obj = item
            .as_object()
            .ok_or_else(|| format!("Finding at index {idx} must be a JSON object."))?;
        findings.push(parse_finding(obj, idx, default_security, now)?);
    }
    let mut report = WorktreeReviewReport {
        id,
        name,
        tag,
        summary,
        findings,
        updated_at: Some(now),
    };
    report.sanitize();
    report
        .validate()
        .map_err(|error| format!("Invalid review report: {error}"))?;
    Ok(report)
}

fn parse_finding(
    obj: &Map<String, Value>,
    idx: usize,
    default_security: bool,
    now: i64,
) -> Result<WorktreeReviewFinding, String> {
    let id = obj
        .get("id")
        .and_then(Value::as_str)
        .filter(|s| valid_id(s))
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| format!("f-{}", idx + 1));
    let title = obj
        .get("title")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("Finding `{id}` is missing a non-empty `title`."))?
        .to_owned();
    let kind = match obj.get("kind").and_then(Value::as_str) {
        Some(raw) if raw.eq_ignore_ascii_case("security") => ReviewKind::Security,
        Some(raw) if raw.eq_ignore_ascii_case("review") => ReviewKind::Review,
        None if default_security => ReviewKind::Security,
        _ => ReviewKind::Review,
    };
    let severity = obj
        .get("severity")
        .and_then(Value::as_str)
        .map(ReviewSeverity::parse)
        .unwrap_or(if matches!(kind, ReviewKind::Security) {
            ReviewSeverity::P1
        } else {
            ReviewSeverity::Info
        });
    let status = match obj.get("status").and_then(Value::as_str) {
        Some(raw) if raw.eq_ignore_ascii_case("resolved") => ReviewStatus::Resolved,
        _ => ReviewStatus::Open,
    };
    let file_path = ["file_path", "file", "path"]
        .iter()
        .find_map(|k| obj.get(*k).and_then(Value::as_str))
        .map(ToOwned::to_owned);
    let line_start = ["line_start", "line"]
        .iter()
        .find_map(|k| obj.get(*k).and_then(Value::as_u64))
        .and_then(|n| u32::try_from(n).ok())
        .filter(|&n| n > 0);
    let line_end = obj
        .get("line_end")
        .and_then(Value::as_u64)
        .and_then(|n| u32::try_from(n).ok())
        .filter(|&n| n > 0);
    let rule = obj
        .get("rule")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);
    let body = obj
        .get("body")
        .or_else(|| obj.get("description"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let suggested_code = obj
        .get("suggested_code")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned);
    Ok(WorktreeReviewFinding {
        id,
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
        created_at: Some(now),
    })
}
