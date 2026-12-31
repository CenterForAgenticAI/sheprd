//! Build the complete, size-checked snapshot before sending any source.

use super::{Error, Result, SCRIPT, failure};
use std::{io::Read as _, path::Path, process::Stdio};

const MAX_PACKED: usize = 128 * 1024 * 1024;

pub(in crate::sandbox) struct Snapshot {
    pub(super) data: Vec<u8>,
    pub(super) files: u32,
    pub(super) skipped: u32,
}

pub(super) fn read(dir: &Path) -> Result<Snapshot> {
    // Package builds can pin host tools without trusting a checkout's PATH.
    let python = option_env!("SHEPRD_SANDBOX_HOST_PYTHON").unwrap_or("/usr/bin/python3");
    let git = option_env!("SHEPRD_SANDBOX_HOST_GIT").unwrap_or("/usr/bin/git");
    read_with(dir, Path::new(python), Path::new(git))
}

pub(super) fn read_with(dir: &Path, python: &Path, git: &Path) -> Result<Snapshot> {
    let mut child = sheprd_client::new_command(python)
        .args(["-ISB", "-c", SCRIPT, "pack"])
        .arg(git)
        .current_dir(dir)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut data = Vec::new();
    let output = child.stdout.take().ok_or(Error::Invalid)?;
    let read = output.take((MAX_PACKED + 9) as u64).read_to_end(&mut data);
    if read.is_err() || data.len() > MAX_PACKED + 8 {
        let _ = child.kill();
        let _ = child.wait();
        read?;
        return Err(Error::Size);
    }
    let status = child.wait()?;
    if !status.success() {
        return Err(failure(status.code()));
    }
    let Some((archive, stats)) = data.split_last_chunk::<8>() else {
        return Err(Error::Invalid);
    };
    let [a, b, c, d, e, f, g, h] = *stats;
    data.truncate(archive.len());
    Ok(Snapshot {
        data,
        files: u32::from_be_bytes([a, b, c, d]),
        skipped: u32::from_be_bytes([e, f, g, h]),
    })
}
