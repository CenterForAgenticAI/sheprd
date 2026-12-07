//! Seeds realistic Claude Code and Codex JSONL session transcripts into a
//! demo profile's `$HOME` so `sheprd-traces` indexes them through its real
//! scanner and SQLite store without touching the user's real history.

use crate::repos::feature_branch;
use chrono::{Duration, Utc};
use serde_json::json;
use std::path::Path;

/// Writes sample Claude Code and Codex session transcripts under `home` for
/// the local host's `projects` (rooted at `projects_dir/<project>`).
pub fn seed(home: &Path, projects_dir: &Path, projects: &[String]) -> std::io::Result<()> {
    let now = Utc::now();
    let claude_root = home.join(".claude").join("projects");
    let codex_dir = home
        .join(".codex")
        .join("sessions")
        .join(now.format("%Y").to_string())
        .join(now.format("%m").to_string())
        .join(now.format("%d").to_string());
    std::fs::create_dir_all(&claude_root)?;
    std::fs::create_dir_all(&codex_dir)?;

    for (index, project) in projects.iter().take(4).enumerate() {
        crate::spec::validate_safe_name(project).map_err(|err| {
            std::io::Error::new(std::io::ErrorKind::InvalidInput, err.to_string())
        })?;
        let cwd = projects_dir.join(project).to_string_lossy().into_owned();
        let branch = feature_branch(project);
        let offset = Duration::hours((index as i64) * 3 + 1);

        let claude_dir = claude_root.join(format!("-demo-{project}"));
        std::fs::create_dir_all(&claude_dir)?;
        let claude_path = claude_dir.join(format!("demo-claude-{index:02}.jsonl"));
        if !claude_path.exists() {
            let content = claude_transcript(
                &format!("demo-claude-{project}-{index:02}"),
                project,
                &cwd,
                &branch,
                now - offset,
            );
            std::fs::write(claude_path, content)?;
        }

        let codex_path = codex_dir.join(format!("rollout-demo-{project}-{index:02}.jsonl"));
        if !codex_path.exists() {
            let content = codex_transcript(
                &format!("demo-codex-{project}-{index:02}"),
                project,
                &cwd,
                &branch,
                now - offset - Duration::minutes(40),
            );
            std::fs::write(codex_path, content)?;
        }
    }
    Ok(())
}

fn claude_transcript(
    session_id: &str,
    project: &str,
    cwd: &str,
    branch: &str,
    start: chrono::DateTime<Utc>,
) -> String {
    let t0 = start.to_rfc3339();
    let t1 = (start + Duration::seconds(4)).to_rfc3339();
    let t2 = (start + Duration::seconds(11)).to_rfc3339();
    let t3 = (start + Duration::seconds(24)).to_rfc3339();
    let lines = [
        json!({
            "type": "summary",
            "timestamp": t0,
            "sessionId": session_id,
            "cwd": cwd,
            "gitBranch": branch,
            "version": "2.1.42",
            "summary": format!("Implement {branch} in {project}")
        }),
        json!({
            "type": "user",
            "timestamp": t0,
            "sessionId": session_id,
            "cwd": cwd,
            "gitBranch": branch,
            "version": "2.1.42",
            "message": {
                "role": "user",
                "content": format!("Review the failing edge case on {branch} in {project} and add a regression test.")
            }
        }),
        json!({
            "type": "assistant",
            "timestamp": t1,
            "sessionId": session_id,
            "cwd": cwd,
            "gitBranch": branch,
            "version": "2.1.42",
            "message": {
                "id": format!("msg_{session_id}_1"),
                "model": "claude-opus-4-6",
                "role": "assistant",
                "usage": {
                    "input_tokens": 18_420,
                    "cache_creation_input_tokens": 4_100,
                    "cache_read_input_tokens": 12_300,
                    "output_tokens": 840
                },
                "content": [
                    {
                        "type": "thinking",
                        "thinking": "Check the burst-window reset boundary and reproduce the off-by-one tick before editing."
                    },
                    {
                        "type": "tool_use",
                        "id": "toolu_demo_1",
                        "name": "Read",
                        "input": { "file_path": format!("{cwd}/README.md") }
                    }
                ]
            }
        }),
        json!({
            "type": "user",
            "timestamp": t2,
            "sessionId": session_id,
            "cwd": cwd,
            "gitBranch": branch,
            "message": {
                "role": "user",
                "content": [
                    {
                        "type": "tool_result",
                        "tool_use_id": "toolu_demo_1",
                        "is_error": false,
                        "content": format!("# {project}\n")
                    }
                ]
            }
        }),
        json!({
            "type": "assistant",
            "timestamp": t3,
            "sessionId": session_id,
            "cwd": cwd,
            "gitBranch": branch,
            "version": "2.1.42",
            "message": {
                "id": format!("msg_{session_id}_2"),
                "model": "claude-opus-4-6",
                "role": "assistant",
                "usage": {
                    "input_tokens": 22_150,
                    "cache_creation_input_tokens": 1_200,
                    "cache_read_input_tokens": 19_800,
                    "output_tokens": 1_190
                },
                "content": [
                    {
                        "type": "text",
                        "text": format!("Fixed the boundary condition in {project} and verified all unit tests pass.")
                    }
                ]
            }
        }),
    ];
    let mut out = String::new();
    for line in lines {
        out.push_str(&line.to_string());
        out.push('\n');
    }
    out
}

fn codex_transcript(
    session_id: &str,
    project: &str,
    cwd: &str,
    branch: &str,
    start: chrono::DateTime<Utc>,
) -> String {
    let t0 = start.to_rfc3339();
    let t1 = (start + Duration::seconds(6)).to_rfc3339();
    let t2 = (start + Duration::seconds(18)).to_rfc3339();
    let lines = [
        json!({
            "timestamp": t0,
            "type": "session_meta",
            "payload": {
                "id": session_id,
                "cwd": cwd,
                "cli_version": "0.42.0",
                "git": { "branch": branch }
            }
        }),
        json!({
            "timestamp": t0,
            "type": "turn_context",
            "payload": { "model": "gpt-5.3-codex" }
        }),
        json!({
            "timestamp": t0,
            "type": "response_item",
            "payload": {
                "type": "message",
                "role": "user",
                "content": format!("Audit benchmark allocations in {project} and trim redundant clones.")
            }
        }),
        json!({
            "timestamp": t1,
            "type": "response_item",
            "payload": {
                "type": "reasoning",
                "summary": [{ "type": "summary_text", "text": "Inspect hot path allocations and verify test suite." }]
            }
        }),
        json!({
            "timestamp": t1,
            "type": "response_item",
            "payload": {
                "type": "function_call",
                "name": "shell",
                "arguments": "{\"cmd\":\"cargo test --lib\"}"
            }
        }),
        json!({
            "timestamp": t2,
            "type": "response_item",
            "payload": {
                "type": "function_call_output",
                "output": "test result: ok. 14 passed; 0 failed"
            }
        }),
        json!({
            "timestamp": t2,
            "type": "response_item",
            "payload": {
                "type": "message",
                "role": "assistant",
                "content": format!("Removed two per-frame vector allocations in {project}; all 14 unit tests pass.")
            }
        }),
        json!({
            "timestamp": t2,
            "type": "event_msg",
            "payload": {
                "type": "token_count",
                "info": {
                    "total_token_usage": {
                        "input_tokens": 14_820,
                        "output_tokens": 920
                    }
                }
            }
        }),
    ];
    let mut out = String::new();
    for line in lines {
        out.push_str(&line.to_string());
        out.push('\n');
    }
    out
}
