//! Automatic agent hook handler (`sheprd lock hook pre-tool-use|release-turn`).
//!
//! Designed for sub-5ms fail-open behavior outside Sheprd, exact Wait-For Graph
//! deadlock blocking, conservative Bash Git-write detection, and post-wait
//! stale-content protection so an agent never silently clobbers edits made by
//! another tab while it was waiting.

use crate::control::client::locks::{
    bash_git::classify_bash_git_write, claim_with_wait, resolve_absolute,
};
use crate::{
    cli::control::LockHookCommand,
    config::{Config, LocksConfig},
    control::{
        client::{Context, env_id},
        protocol::{
            ErrorCode, Request, Response,
            locks::{LockOp, LockProvenance, Reply},
        },
    },
};
use serde_json::Value;
use std::{
    io::Read as _,
    path::{Path, PathBuf},
    process::ExitCode,
    time::SystemTime,
};

/// Maximum stdin payload read from a PreToolUse hook (4 MiB). Larger payloads
/// are explicitly blocked rather than truncated so large edits never silently
/// bypass file-lock coordination.
pub(crate) const MAX_HOOK_STDIN: u64 = 4 * 1024 * 1024;
/// Exit code used by Claude Code / Codex PreToolUse hooks to block a tool call
/// and deliver the stderr message back to the agent.
const HOOK_BLOCK_EXIT: u8 = 2;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum HookInputError {
    Oversized(u64),
    InvalidJson,
}

/// Reads and parses a PreToolUse JSON payload from `reader`, returning
/// `Err(HookInputError::Oversized)` if the payload exceeds `max_bytes`.
pub(crate) fn parse_hook_stdin(
    reader: impl std::io::Read,
    max_bytes: u64,
) -> Result<Option<Value>, HookInputError> {
    let mut bytes = Vec::new();
    let _ = reader
        .take(max_bytes.saturating_add(1))
        .read_to_end(&mut bytes);
    if bytes.len() as u64 > max_bytes {
        return Err(HookInputError::Oversized(max_bytes));
    }
    let raw = String::from_utf8(bytes).map_err(|_| HookInputError::InvalidJson)?;
    if raw.trim().is_empty() {
        return Ok(None);
    }
    serde_json::from_str(&raw)
        .map(Some)
        .map_err(|_| HookInputError::InvalidJson)
}

/// Extracted lock target from a tool invocation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct HookTarget {
    pub path: PathBuf,
    /// Only file edits need post-wait stale-content checks; repo-wide directory
    /// locks (from Bash Git writes) skip per-file fingerprint checks.
    pub check_stale: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FileFingerprint {
    pub exists: bool,
    pub len: u64,
    pub modified: Option<SystemTime>,
}

impl FileFingerprint {
    pub(crate) fn capture(path: &Path) -> Self {
        match std::fs::metadata(path) {
            Ok(meta) => Self {
                exists: true,
                len: meta.len(),
                modified: meta.modified().ok(),
            },
            Err(_) => Self {
                exists: false,
                len: 0,
                modified: None,
            },
        }
    }
}

/// Checks whether automatic hook locking is active for this process.
fn hooks_enabled() -> bool {
    if let Some(raw) = env_id("SHEPRD_LOCK_AUTO") {
        let lower = raw.trim().to_ascii_lowercase();
        if matches!(lower.as_str(), "0" | "false" | "off" | "no") {
            return false;
        }
        if matches!(lower.as_str(), "1" | "true" | "on" | "yes") {
            return true;
        }
    }
    Config::effective_value("locks.auto_hooks")
        .ok()
        .flatten()
        .and_then(|(value, _)| value.as_bool())
        .unwrap_or(false)
}

fn configured_hook_wait() -> u64 {
    Config::effective_value("locks.hook_wait_seconds")
        .ok()
        .flatten()
        .and_then(|(value, _)| value.as_integer())
        .and_then(|n| u64::try_from(n).ok())
        .unwrap_or_else(|| LocksConfig::default().hook_wait_seconds)
        .clamp(1, crate::control::protocol::MAX_WAIT_SECONDS)
}

fn in_sheprd_pane() -> bool {
    env_id("HERDR_PANE_ID").is_some() || env_id("HC_TERMINAL_ID").is_some()
}

/// Entrypoint for `sheprd lock hook pre-tool-use|release-turn`.
pub(crate) fn run(command: LockHookCommand, context: &Context) -> ExitCode {
    if !in_sheprd_pane() {
        return ExitCode::SUCCESS;
    }
    match command {
        LockHookCommand::ReleaseTurn => run_release_turn(context),
        LockHookCommand::PreToolUse { wait } => run_pre_tool_use(wait, context),
    }
}

fn run_release_turn(context: &Context) -> ExitCode {
    let _ = context.call(
        Request::Lock,
        LockOp::Release {
            paths: Vec::new(),
            all: true,
            hook_only: true,
        },
    );
    ExitCode::SUCCESS
}

fn run_pre_tool_use(wait_override: Option<u64>, context: &Context) -> ExitCode {
    if !hooks_enabled() {
        return ExitCode::SUCCESS;
    }

    let payload: Value = match parse_hook_stdin(std::io::stdin(), MAX_HOOK_STDIN) {
        Ok(Some(value)) => value,
        Ok(None) | Err(HookInputError::InvalidJson) => return ExitCode::SUCCESS,
        Err(HookInputError::Oversized(limit)) => {
            eprintln!(
                "Blocked: PreToolUse hook payload exceeded the {limit}-byte limit; refusing to bypass Sheprd file locks. Claim the target path manually with `sheprd lock claim <path>` or split the edit."
            );
            return ExitCode::from(HOOK_BLOCK_EXIT);
        }
    };

    let cwd = payload
        .get("cwd")
        .and_then(Value::as_str)
        .map(PathBuf::from)
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("."));

    let targets = match extract_hook_targets(&payload, &cwd) {
        Ok(targets) => targets,
        Err(message) => {
            eprintln!("{message}");
            return ExitCode::from(HOOK_BLOCK_EXIT);
        }
    };
    if targets.is_empty() {
        return ExitCode::SUCCESS;
    }

    let pre_fingerprints: Vec<(PathBuf, FileFingerprint)> = targets
        .iter()
        .filter(|target| target.check_stale)
        .map(|target| (target.path.clone(), FileFingerprint::capture(&target.path)))
        .collect();

    let paths = match targets
        .iter()
        .map(|target| resolve_absolute(&target.path, &cwd))
        .collect::<crate::Result<Vec<_>>>()
    {
        Ok(paths) => paths,
        Err(error) => return unconfirmed(error),
    };

    let tool_name = payload
        .get("tool_name")
        .or_else(|| payload.get("tool"))
        .and_then(Value::as_str)
        .unwrap_or("tool");
    let wait_seconds = wait_override.unwrap_or_else(configured_hook_wait);

    let result = claim_with_wait(
        context,
        paths,
        wait_seconds,
        Some(format!("hook:{tool_name}")),
        LockProvenance::Hook,
        false,
    );
    match result {
        Ok(response) => claim_exit(Ok(response), &pre_fingerprints),
        Err(crate::Error::Control(error)) => claim_exit(Err(error), &pre_fingerprints),
        Err(error) => unconfirmed(error),
    }
}

fn unconfirmed(error: impl std::fmt::Display) -> ExitCode {
    eprintln!(
        "Blocked: could not confirm the Sheprd file lock ({error}). Check lock ownership before retrying."
    );
    ExitCode::from(HOOK_BLOCK_EXIT)
}

pub(super) fn claim_exit(
    result: Result<Response, crate::control::Error>,
    pre_fingerprints: &[(PathBuf, FileFingerprint)],
) -> ExitCode {
    match result {
        Ok(Response::Lock {
            reply: Reply::Claimed { .. },
        }) => {
            // A slow UI or filesystem can hide an intervening edit even if
            // the server never needed to park behind another holder.
            let stale = find_stale_files(pre_fingerprints);
            if stale.is_empty() {
                return ExitCode::SUCCESS;
            }
            let listed = stale
                .iter()
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>()
                .join(", ");
            eprintln!(
                "Files changed during lock acquisition: {listed}. Your tab holds the lock. Re-read the files before retrying the edit."
            );
            ExitCode::from(HOOK_BLOCK_EXIT)
        }
        // Only a missing listener means Sheprd is absent. A busy or inaccessible
        // socket can still have active locks.
        Err(crate::control::Error::Unavailable { source, .. })
            if matches!(
                source.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused
            ) =>
        {
            ExitCode::SUCCESS
        }
        Err(crate::control::Error::Rejected {
            code: ErrorCode::Deadlock,
            message,
        }) => {
            eprintln!(
                "Blocked to prevent deadlock: {message}. Release locks or coordinate with the other tab before retrying."
            );
            ExitCode::from(HOOK_BLOCK_EXIT)
        }
        Err(error) => unconfirmed(error),
        Ok(_) => unconfirmed("unexpected response"),
    }
}

/// Returns files whose `(exists, len, modified)` changed while waiting.
pub(crate) fn find_stale_files(before: &[(PathBuf, FileFingerprint)]) -> Vec<PathBuf> {
    before
        .iter()
        .filter(|(path, old)| FileFingerprint::capture(path) != *old)
        .map(|(path, _)| path.clone())
        .collect()
}

/// Parses Claude Code / Codex / OpenCode PreToolUse JSON payloads into lock targets.
/// Returns `Err(message)` when a mutating tool target cannot be resolved safely
/// and must be blocked rather than silently bypassing locks.
pub(crate) fn extract_hook_targets(payload: &Value, cwd: &Path) -> Result<Vec<HookTarget>, String> {
    let tool = payload
        .get("tool_name")
        .or_else(|| payload.get("tool"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let input = payload
        .get("tool_input")
        .or_else(|| payload.get("input"))
        .or_else(|| payload.get("args"))
        .unwrap_or(&Value::Null);

    let mut targets = Vec::new();
    let push_file = |raw: &str, targets: &mut Vec<HookTarget>| {
        if raw.is_empty() {
            return;
        }
        let path = resolve_path(raw, cwd);
        if !targets.iter().any(|t| t.path == path) {
            targets.push(HookTarget {
                path,
                check_stale: true,
            });
        }
    };

    match tool {
        "Edit" | "Write" | "edit" | "write" | "edit_file" | "write_file" => {
            if let Some(p) = input
                .get("file_path")
                .or_else(|| input.get("path"))
                .and_then(Value::as_str)
            {
                push_file(p, &mut targets);
            }
        }
        "NotebookEdit" | "notebook_edit" => {
            if let Some(p) = input
                .get("notebook_path")
                .or_else(|| input.get("file_path"))
                .or_else(|| input.get("path"))
                .and_then(Value::as_str)
            {
                push_file(p, &mut targets);
            }
        }
        "MultiEdit" | "multi_edit" => {
            if let Some(p) = input
                .get("file_path")
                .or_else(|| input.get("path"))
                .and_then(Value::as_str)
            {
                push_file(p, &mut targets);
            }
            if let Some(edits) = input.get("edits").and_then(Value::as_array) {
                for edit in edits {
                    if let Some(p) = edit
                        .get("file_path")
                        .or_else(|| edit.get("path"))
                        .and_then(Value::as_str)
                    {
                        push_file(p, &mut targets);
                    }
                }
            }
        }
        "apply_patch" => {
            let patch_text = input
                .as_str()
                .or_else(|| input.get("patch").and_then(Value::as_str))
                .or_else(|| input.get("input").and_then(Value::as_str))
                .unwrap_or("");
            for path in extract_apply_patch_paths(patch_text) {
                push_file(&path, &mut targets);
            }
        }
        "Bash" | "bash" | "shell" | "exec_command" | "run_shell_command" => {
            if let Some(cmd) = input
                .get("command")
                .or_else(|| input.get("cmd"))
                .and_then(Value::as_str)
            {
                for root in classify_bash_git_write(cmd, cwd)? {
                    if !targets.iter().any(|t| t.path == root) {
                        targets.push(HookTarget {
                            path: root,
                            check_stale: false,
                        });
                    }
                }
            }
        }
        _ => {}
    }
    Ok(targets)
}

fn resolve_path(raw: &str, cwd: &Path) -> PathBuf {
    let p = Path::new(raw);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        cwd.join(p)
    }
}

fn extract_apply_patch_paths(patch: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in patch.lines() {
        for prefix in [
            "*** Update File: ",
            "*** Add File: ",
            "*** Delete File: ",
            "*** Move to: ",
        ] {
            if let Some(rest) = line.strip_prefix(prefix) {
                let trimmed = rest.trim();
                if !trimmed.is_empty() {
                    out.push(trimmed.to_owned());
                }
            }
        }
    }
    out
}
