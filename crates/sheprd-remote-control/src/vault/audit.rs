//! `STATE_DIR/vault/audit.jsonl`: which phone wrote or removed which key,
//! where, and how it ended. Never a value, nor a hash of one, which for a
//! short token would be a dictionary target.

use crate::control::vault::Target;
use serde::Serialize;
use std::{fs, io::Write as _, path::Path};

/// The log is renamed to `audit.jsonl.1`, replacing the last, past this.
const MAX_LOG: u64 = 1024 * 1024;

#[derive(Serialize)]
pub(super) struct Event<'a, T: Serialize> {
    /// Unix seconds.
    pub(super) time: u64,
    pub(super) action: &'static str,
    pub(super) name: &'a str,
    pub(super) device: &'a str,
    pub(super) target: &'a Target,
    pub(super) dest: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) request: Option<&'a str>,
    pub(super) result: T,
}

/// Appends `event` in `dir`. A log that cannot be written stops nothing,
/// as the write it tells of already happened.
pub(super) fn append<T: Serialize>(dir: &Path, event: &Event<'_, T>) {
    if let Err(error) = try_append(dir, event) {
        tracing::warn!(%error, "could not write the vault's audit log");
    }
}

fn try_append<T: Serialize>(dir: &Path, event: &Event<'_, T>) -> std::io::Result<()> {
    let path = dir.join("audit.jsonl");
    let mut line = serde_json::to_vec(event)?;
    line.push(b'\n');
    if fs::metadata(&path).is_ok_and(|meta| meta.len() + line.len() as u64 > MAX_LOG) {
        fs::rename(&path, dir.join("audit.jsonl.1"))?;
    }
    let mut options = fs::OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    options.open(&path)?.write_all(&line)
}
