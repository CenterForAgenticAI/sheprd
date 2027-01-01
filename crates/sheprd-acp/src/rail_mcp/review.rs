//! Worktree-scoped agent review tools for `sheprd-rail` MCP: publish structured
//! code or security review findings directly into the unified **Review issues**
//! section of the right sidebar across every chat tab in this worktree.

use crate::rail_mcp::{RailHandler, send_command, unix_now};
use serde_json::{Map, Value, json};
use sheprd_chat_protocol::{
    Command, MAX_REVIEW_FINDINGS, MAX_WORKTREE_REVIEW_REPORTS, ReviewReportInput, ReviewStatus,
    WorktreeReviewReport, rail::valid_id, worktree_reviews::DEFAULT_REPORT_ID,
};
use sheprd_mcp::{Annotations, Tool, ToolResult};

pub(super) const PUBLISH: &str = "review_publish";
pub(super) const RESOLVE: &str = "review_resolve";
pub(super) const CLEAR: &str = "review_clear";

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
                 `findings` array when the review is clean. The reply lists each finding's id for \
                 `review_resolve`."
            ),
            input_schema: publish_schema(),
            annotations: write,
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
            annotations: write,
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
                        "id": {
                            "type": "string",
                            "pattern": "^[A-Za-z0-9_-]{1,64}$",
                            "description": "Letters, digits, `-`, and `_`; `f-N` when left out."
                        },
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
                    "additionalProperties": false,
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
        let reply = published(&report);
        let command = Command::UpsertWorktreeReview {
            report: Box::new(report),
        };
        match send_command(&self.address, command) {
            Ok(()) => ToolResult::text(reply),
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
    serde_json::from_value::<ReviewReportInput>(Value::Object(args.clone()))
        .map_err(|error| format!("Invalid review report: {error}"))?
        .into_report(unix_now())
        .map_err(|error| format!("Invalid review report: {error}"))
}

/// What the agent is told of `report` once published: its findings' ids are
/// the only way to resolve them later, and it may not have chosen them.
pub(super) fn published(report: &WorktreeReviewReport) -> String {
    let open = report
        .findings
        .iter()
        .filter(|finding| finding.status == ReviewStatus::Open)
        .count();
    let mut text = format!(
        "Published worktree review `{}` ({}): {open} open, {} total finding(s) in Review issues.",
        report.id,
        report.name,
        report.findings.len()
    );
    if !report.findings.is_empty() {
        text.push_str(" Pass these ids to `review_resolve`:");
        for finding in &report.findings {
            text.push_str(&format!("\n- `{}`: {}", finding.id, finding.title));
        }
    }
    text
}
