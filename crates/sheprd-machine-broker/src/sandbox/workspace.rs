//! Exchange a tracked worktree with a sandbox over its existing driver lease.
//! Only the caller's import path is opened locally. The guest returns review
//! text, never a list of paths for the host to read or write.

mod snapshot;
#[cfg(all(test, unix))]
#[allow(clippy::unwrap_used)]
mod tests;

use super::{Client, Options, driving};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use sheprd_machine_broker_client::protocol::LeaseId;
use std::{
    io::{self, Write as _},
    path::Path,
    process::ExitCode,
    time::{Duration, Instant},
};

pub(super) const GUEST_DIR: &str = "/workspace";
const SCRIPT: &str = include_str!("workspace/guest.py");
// Two base64 arguments fit under both Linux's per-argument limit and the
// broker's 256 KiB JSON frame, including the embedded program and envelope.
const CHUNK: usize = 144 * 1024;
const PATCH_LIMIT: usize = 768 * 1024;

#[derive(Debug, thiserror::Error)]
pub(super) enum Error {
    #[error(transparent)]
    Broker(#[from] sheprd_machine_broker_client::Error),
    #[error("cannot pack the checkout with host Python 3: {0}")]
    Checkout(#[from] io::Error),
    #[error("cannot generate an upload name: {0}")]
    Random(#[from] getrandom::Error),
    #[error("workspace exceeds 128 MiB compressed")]
    Size,
    #[error("sandbox workspace operation timed out or returned truncated output")]
    Incomplete,
    #[error("invalid sandbox workspace response")]
    Invalid,
    #[error("patch must be UTF-8 text without terminal control characters")]
    Text,
    #[error("workspace operation failed: {0}")]
    Refused(&'static str),
}

type Result<T> = std::result::Result<T, Error>;

/// Neither traceback nor guest stderr (possibly containing source or control
/// characters) belongs in a terminal diagnostic.
fn failure(status: Option<i32>) -> Error {
    Error::Refused(match status {
        Some(11) => {
            "too much data (20,000 tracked files, 16 MiB per file, 256 MiB total, 768 KiB patch)"
        }
        Some(12) => "Git failed. Check the checkout, Git installation and sandbox import baseline",
        Some(13) => "file changed during transfer",
        Some(14) => "resolve Git index conflicts first",
        Some(15) => "no eligible tracked files to import",
        Some(16) => "unsafe path, link, special file or possible secret in the tracked files",
        Some(17) => "/workspace already exists. Use a fresh sandbox to preserve existing work",
        Some(18) => "no imported workspace in this sandbox",
        _ => "check the directory, file permissions, Python 3 and Git",
    })
}

pub(super) fn run(
    action: &str,
    client: &mut Client,
    opts: &Options,
) -> std::result::Result<ExitCode, String> {
    let (name, source) = match (action, opts.positional.as_slice()) {
        ("import", [name]) => (name, Some(Path::new("."))),
        ("import", [name, dir]) => (name, Some(Path::new(dir))),
        ("diff", [name]) => (name, None),
        _ => return Err("usage: sandbox import NAME [DIR] or sandbox diff NAME".into()),
    };
    let tree = if let Some(dir) = source {
        // Reject a desktop before reading any files. Driving checks the
        // machine again after packing, in case it was replaced meanwhile.
        super::require_sandbox(client, name)?;
        Some(pack(dir)?)
    } else {
        None
    };
    eprintln!("Opening sandbox workspace…");
    let patch = driving(client, name, |client, lease| {
        client.start(lease)?;
        Ok(match tree {
            Some(tree) => import(client, lease, tree).map(|()| None),
            None => diff(client, lease, Path::new(".")).map(Some),
        })
    })?
    .map_err(|error| error.to_string())?;
    let mut out = io::stdout().lock();
    if opts.json {
        let mut value = serde_json::json!({"machine": name, "directory": GUEST_DIR});
        if let Some(patch) = patch {
            value["patch"] = patch.into();
        }
        writeln!(out, "{value}")
    } else if let Some(patch) = patch {
        out.write_all(patch.as_bytes())
    } else {
        writeln!(out, "Imported into {name} at {GUEST_DIR}")
    }
    .map_err(|error| error.to_string())?;
    Ok(ExitCode::SUCCESS)
}

/// Only the Ubuntu guest runs these commands. Host paths never cross the socket.
fn command(operation: &str) -> Vec<String> {
    ["/usr/bin/python3", "-ISB", "-c", SCRIPT, operation]
        .map(str::to_owned)
        .into()
}

fn execute(client: &mut Client, lease: &LeaseId, argv: Vec<String>) -> Result<String> {
    let reply = client.agent_exec(lease, argv, Some("/".to_owned()), 60_000)?;
    if reply.truncated || reply.timed_out {
        return Err(Error::Incomplete);
    }
    if reply.status != Some(0) {
        return Err(failure(reply.status));
    }
    Ok(reply.stdout)
}

fn receive(token: &str, offset: usize, data: &[u8], last: bool) -> Vec<String> {
    let mut argv = command("receive");
    argv.push(token.to_owned());
    argv.push(offset.to_string());
    argv.push(if last { "last" } else { "more" }.into());
    argv.extend(data.chunks(CHUNK / 2).map(|part| STANDARD.encode(part)));
    argv
}

/// Local I/O can take longer than a lease. Finish it before claiming a guest.
pub(super) fn pack(dir: &Path) -> std::result::Result<snapshot::Snapshot, String> {
    eprintln!("Packing tracked files…");
    snapshot::read(dir).map_err(|error| error.to_string())
}

/// The caller starts the machine and owns the lease, including on failure.
pub(super) fn import(client: &mut Client, lease: &LeaseId, tree: snapshot::Snapshot) -> Result<()> {
    eprintln!(
        "Sending {} tracked files ({} excluded)…",
        tree.files, tree.skipped
    );
    let mut random = [0u8; 16];
    getrandom::fill(&mut random)?;
    let token = format!("{:032x}", u128::from_be_bytes(random));
    let mut progress = Instant::now();
    let total = tree.data.len();
    for (index, data) in tree.data.chunks(CHUNK).enumerate() {
        let offset = index * CHUNK;
        let last = offset + data.len() == total;
        if progress.elapsed() >= Duration::from_secs(2) {
            eprintln!("Sending workspace… {}%", offset * 100 / total);
            progress = Instant::now();
        }
        let argv = receive(&token, offset, data, last);
        if !execute(client, lease, argv)?.is_empty() {
            return Err(Error::Invalid);
        }
    }
    Ok(())
}

/// The baseline travels with the sandbox, even if the caller has since
/// edited or removed the original checkout or is using a different client.
pub(super) fn diff(client: &mut Client, lease: &LeaseId, _dir: &Path) -> Result<String> {
    let encoded = execute(client, lease, command("diff"))?;
    patch(&encoded)
}

fn patch(encoded: &str) -> Result<String> {
    if encoded.len() > PATCH_LIMIT.div_ceil(3) * 4 {
        return Err(Error::Invalid);
    }
    let bytes = STANDARD.decode(encoded).map_err(|_| Error::Invalid)?;
    let text = String::from_utf8(bytes).map_err(|_| Error::Text)?;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c.is_control()
            && !matches!(c, '\n' | '\t')
            && !(c == '\r' && chars.peek() == Some(&'\n'))
        {
            return Err(Error::Text);
        }
    }
    Ok(text)
}
