//! Build the complete, size-checked snapshot before sending any source.

use super::{Error, Result, command, failure};
use std::{io::Read as _, path::Path, process::Stdio};

const MAX_PACKED: usize = 128 * 1024 * 1024;

pub(super) struct Snapshot {
    pub(super) data: Vec<u8>,
    pub(super) files: u32,
    pub(super) skipped: u32,
}

pub(super) fn read(dir: &Path) -> Result<Snapshot> {
    let argv = command("pack");
    let mut child = sheprd_client::new_command(&argv[0])
        .args(&argv[1..])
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
