//! Clearing what earlier updates of Sheprd VM left beside the app: the version
//! each replaced and its download. They hide in the person's Applications
//! folder, so anything not understood stays.
use super::{Installation, location::owned, read_request, release};
use crate::{Product, error::Result, install::location::no_links};
use serde::Deserialize;
use std::{
    fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{atomic::AtomicBool, mpsc},
    thread,
    time::{Duration, Instant},
};

pub(super) const PREFIX: &str = ".herdr-update-";
/// What replaced a running version, kept to go back to.
pub(super) const BACKUP: &str = "previous-installation";
pub(super) const RESULT: &str = "install-result.txt";
/// How [`RESULT`] begins before the app has quit, and after it worked.
pub(super) const ARMED: &str = "Helper armed;";
pub(super) const INSTALLED: &str = "Update installed";

const LSOF: &str = "/usr/sbin/lsof";
const LSOF_TIMEOUT: Duration = Duration::from_secs(20);
/// More files than an app has are not one's backup.
const MAX_FILES: usize = 2000;

/// Removes the stages beside `installation` that nothing needs any more. Call
/// it holding the update lock, so that no other updater is using one.
pub(super) fn remove_old(installation: &Installation, cancel: &AtomicBool) {
    remove_old_with(installation, cancel, |files| {
        unused(&installation.executable, files)
    });
}

/// `unused` says that no program has any of the files open, or `false` when
/// that cannot be told.
fn remove_old_with(
    installation: &Installation,
    cancel: &AtomicBool,
    mut unused: impl FnMut(&[PathBuf]) -> bool,
) {
    let Some(entries) = installation
        .destination
        .parent()
        .and_then(|parent| fs::read_dir(parent).ok())
    else {
        return;
    };
    for stage in entries.flatten().map(|entry| entry.path()) {
        if super::check(cancel).is_err() {
            return;
        }
        let Ok(true) = is_spent(&stage, installation.uid) else {
            continue;
        };
        // A machine that ran through the update still runs from its backup.
        let Some(files) = files_in(&stage) else {
            continue;
        };
        if !unused(&files) {
            tracing::info!(category = "updater", "an earlier version is still in use");
            continue;
        }
        // Does not follow links, not even one swapped in meanwhile.
        if let Err(error) = fs::remove_dir_all(&stage) {
            tracing::warn!(category = "updater", %error, "could not remove an earlier version");
        }
    }
}

/// Whether `stage` is one Sheprd VM's updater made, and holds nothing worth
/// recovering: its update worked, or never got as far as touching the app.
fn is_spent(stage: &Path, uid: u32) -> Result<bool> {
    #[derive(Deserialize)]
    struct Family {
        schema: u32,
    }

    if !stage
        .file_name()
        .is_some_and(|name| name.as_encoded_bytes().starts_with(PREFIX.as_bytes()))
    {
        return Ok(false);
    }
    no_links(stage)?;
    if owned(stage, uid, true)?.mode() & 0o077 != 0 {
        return Ok(false);
    }
    // Sheprd's own updates leave theirs in the same folder.
    let request = read_request(stage, uid)?;
    let family: Family = serde_json::from_slice(&request.manifest)?;
    if family.schema != release::Format::standalone(Product::Vm).schema() {
        return Ok(false);
    }
    let backup = present(&stage.join(BACKUP))?;
    let result = stage.join(RESULT);
    if !present(&result)? {
        return Ok(!backup);
    }
    owned(&result, uid, false)?;
    let result = fs::read(&result).map_err(super::io)?;
    Ok(result.starts_with(INSTALLED.as_bytes())
        || (!backup && result.starts_with(ARMED.as_bytes())))
}

fn present(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(super::io(error)),
    }
}

/// Every regular file below `root`, or `None` if they cannot all be listed.
fn files_in(root: &Path) -> Option<Vec<PathBuf>> {
    let mut files = Vec::new();
    let mut folders = vec![root.to_owned()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).ok()? {
            let entry = entry.ok()?;
            // The kind of the entry itself, not of what a link leads to.
            let kind = entry.file_type().ok()?;
            if kind.is_dir() {
                folders.push(entry.path());
            } else if kind.is_file() {
                files.push(entry.path());
            }
            if files.len() + folders.len() > MAX_FILES {
                return None;
            }
        }
    }
    Some(files)
}

/// Whether no program runs from `files` or has one open. `own` is this
/// program, asked about too: an answer that misses it is not to be trusted.
fn unused(own: &Path, files: &[PathBuf]) -> bool {
    let mut command = sheprd_client::new_command(LSOF);
    // No host or port names, no warnings, and only the numbers of processes.
    command.args(["-nPwt", "--"]).arg(own).args(files);
    holders(command).is_some_and(|said| only(&said, std::process::id()))
}

/// Whether the processes `said` lists are `own` alone.
fn only(said: &str, own: u32) -> bool {
    let mut found = said.lines().map(|line| line.trim().parse::<u32>());
    let all_own = found.all(|pid| pid == Ok(own));
    all_own && !said.trim().is_empty()
}

/// What `lsof` prints. Its status is no help: it fails whenever one of the
/// files is not open, which is the hope.
fn holders(mut command: Command) -> Option<String> {
    let mut child = command
        .env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    let (sender, receiver) = mpsc::sync_channel(1);
    thread::spawn(move || {
        let mut said = String::new();
        let read = std::io::Read::read_to_string(&mut stdout, &mut said);
        let _ = sender.send(read.map(|_| said));
    });
    let said = receiver.recv_timeout(LSOF_TIMEOUT);
    // It closes its output only at the end, so one still running is stuck.
    let start = Instant::now();
    let ended = said.is_ok()
        && loop {
            match child.try_wait() {
                Ok(Some(status)) => break status.code().is_some(),
                Ok(None) if start.elapsed() < Duration::from_secs(1) => {
                    thread::sleep(Duration::from_millis(10));
                }
                _ => break false,
            }
        };
    if !ended {
        super::kill(&mut child);
        return None;
    }
    said.ok()?.ok()
}

#[cfg(test)]
mod tests;
