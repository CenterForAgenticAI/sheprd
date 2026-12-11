//! `STATE_DIR/signing/audit.jsonl`: what was asked, and how it ended. For
//! convenience: an agent here could edit it, so the device's own log is the
//! one to trust.

use serde::Serialize;
use std::{fs, io::Write as _, path::Path};

/// The log is renamed to `audit.jsonl.1`, replacing the last, past this.
const MAX_LOG: u64 = 1024 * 1024;

#[derive(Serialize)]
pub(super) struct Event<'a> {
    /// Unix seconds.
    pub(super) time: u64,
    pub(super) action: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) device: Option<&'a str>,
    #[serde(skip_serializing_if = "str::is_empty")]
    pub(super) request: &'a str,
    #[serde(skip_serializing_if = "str::is_empty")]
    pub(super) subject: &'a str,
}

/// A log that cannot be written stops nothing: what it tells of happened.
pub(super) fn append(dir: &Path, event: &Event<'_>) {
    if let Err(error) = try_append(dir, event) {
        tracing::warn!(%error, "could not write the signing log");
    }
}

fn try_append(dir: &Path, event: &Event<'_>) -> std::io::Result<()> {
    let path = dir.join("audit.jsonl");
    let mut line = serde_json::to_vec(event)?;
    line.push(b'\n');
    if fs::metadata(&path).is_ok_and(|meta| meta.len() + line.len() as u64 > MAX_LOG) {
        fs::rename(&path, dir.join("audit.jsonl.1"))?;
    }
    let mut options = fs::OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(&path)?.write_all(&line)
}
