//! Direct delivery of local files and directories to a chosen destination on a
//! POSIX remote host, using atomic `.sheprd-part.*` staging and non-clobbering
//! `keep_both` naming (`name (2).ext`).

use super::{Error, LINE_LIMIT, Result};
use crate::catalog::validate_target;
use std::{path::PathBuf, process::Command, sync::atomic::AtomicBool};

/// Where files dropped onto a remote host land.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeliveryDestination {
    /// `$HOME/sheprd-inbox` (created if absent).
    Inbox,
    /// An existing directory on the remote host (for example, a workspace checkout).
    Directory(String),
}

impl DeliveryDestination {
    fn validate(&self) -> Result<()> {
        match self {
            Self::Inbox => Ok(()),
            Self::Directory(path) => {
                if path.is_empty() || path.len() > LINE_LIMIT || path.chars().any(char::is_control)
                {
                    return Err(Error::UploadName);
                }
                Ok(())
            }
        }
    }
}

/// Deliver regular files and directories to `destination` on a POSIX SSH host.
///
/// Blocking: call only on a background worker. Accepts at most 256 paths;
/// existing files or directories at the destination are never overwritten
/// (`name (2).ext` is picked instead). Linux and macOS clients only.
pub fn deliver_to_host(
    target: &str,
    paths: &[PathBuf],
    destination: &DeliveryDestination,
    cancelled: &AtomicBool,
    progress: impl FnMut(u64, u64),
) -> Result<Vec<String>> {
    validate_target(target)?;
    deliver_to_host_with(paths, destination, cancelled, progress, |script| {
        Ok(crate::ssh::command(target, script))
    })
}

/// Deliver regular files and directories through a caller-selected POSIX
/// command route (such as SSH or a cloud provider exec command).
pub fn deliver_to_host_with(
    paths: &[PathBuf],
    destination: &DeliveryDestination,
    cancelled: &AtomicBool,
    progress: impl FnMut(u64, u64),
    command: impl FnMut(&str) -> Result<Command>,
) -> Result<Vec<String>> {
    if paths.len() > 256 {
        return Err(Error::UploadPathLimit);
    }
    destination.validate()?;
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        posix::deliver(paths, destination, cancelled, progress, command)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let _ = (paths, destination, cancelled, progress, command);
        Err(Error::UploadUnsupported)
    }
}

/// Split a basename into `(stem, ext)` for `keep_both` suffixes (`stem (2)ext`).
/// Directories keep the whole name as `stem` so `v1.0` becomes `v1.0 (2)`.
pub(super) fn split_keep_both(name: &str, is_dir: bool) -> (&str, &str) {
    if is_dir {
        return (name, "");
    }
    for compound in [".tar.gz", ".tar.zst", ".tar.bz2", ".tar.xz", ".tar.lz4"] {
        if let Some(stem) = name.strip_suffix(compound)
            && !stem.is_empty()
            && stem != "."
        {
            return (stem, compound);
        }
    }
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && !ext.is_empty() => {
            (&name[..stem.len()], &name[stem.len()..])
        }
        _ => (name, ""),
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod posix {
    use super::*;
    use crate::{
        StorageOperation,
        ssh::{ChildGuard, quote},
        upload::posix::{check, copy, finish, line, retry, shell, spawn, total_size, write_bytes},
    };
    use std::{
        fs::{self, File},
        io::Read,
        net::Shutdown,
        os::unix::net::UnixStream,
        path::Path,
        process::Stdio,
        time::{Duration, Instant},
    };

    const CHUNK: usize = 65536;
    const POLL: Duration = Duration::from_millis(10);
    const MAX_DIR_ENTRIES: usize = 20_000;
    const MAX_DIR_DEPTH: usize = 64;

    enum Source {
        File {
            file: File,
            name: String,
            len: u64,
        },
        Directory {
            parent: PathBuf,
            name: String,
            est_bytes: u64,
        },
    }

    fn walk_dir_size(
        dir: &Path,
        depth: usize,
        entries: &mut usize,
        cancelled: &AtomicBool,
    ) -> Result<u64> {
        if depth > MAX_DIR_DEPTH {
            return Err(Error::UploadPathLimit);
        }
        check(cancelled, Instant::now())?;
        let mut total = 0u64;
        let read = fs::read_dir(dir)
            .map_err(|e| Error::storage(StorageOperation::Open, dir, Error::UploadIo(e)))?;
        for entry in read {
            check(cancelled, Instant::now())?;
            *entries += 1;
            if *entries > MAX_DIR_ENTRIES {
                return Err(Error::UploadPathLimit);
            }
            let entry = entry
                .map_err(|e| Error::storage(StorageOperation::Metadata, dir, Error::UploadIo(e)))?;
            let path = entry.path();
            let meta = fs::symlink_metadata(&path).map_err(|e| {
                Error::storage(StorageOperation::Metadata, &path, Error::UploadIo(e))
            })?;
            if meta.is_file() {
                total = total
                    .checked_add(meta.len())
                    .ok_or(Error::UploadSizeOverflow)?;
            } else if meta.is_dir() {
                let sub = walk_dir_size(&path, depth + 1, entries, cancelled)?;
                total = total.checked_add(sub).ok_or(Error::UploadSizeOverflow)?;
            } else if meta.file_type().is_symlink() {
                // Keep internal symlinks untouched in the tar archive.
            } else {
                return Err(Error::UploadNotFile);
            }
        }
        Ok(total)
    }

    fn prepare(paths: &[PathBuf], cancelled: &AtomicBool) -> Result<(Vec<Source>, u64)> {
        let mut sources = Vec::with_capacity(paths.len());
        let mut sizes = Vec::with_capacity(paths.len());
        for path in paths {
            check(cancelled, Instant::now())?;
            let name = path
                .file_name()
                .and_then(|s| s.to_str())
                .filter(|s| {
                    !s.is_empty() && !matches!(*s, "." | "..") && !s.chars().any(char::is_control)
                })
                .ok_or(Error::UploadName)?;
            let fd = rustix::fs::open(
                path,
                rustix::fs::OFlags::RDONLY
                    | rustix::fs::OFlags::NONBLOCK
                    | rustix::fs::OFlags::CLOEXEC,
                rustix::fs::Mode::empty(),
            )
            .map_err(|e| Error::storage(StorageOperation::Open, path, Error::UploadIo(e.into())))?;
            let file = File::from(fd);
            check(cancelled, Instant::now())?;
            let metadata = file.metadata().map_err(|e| {
                Error::storage(StorageOperation::Metadata, path, Error::UploadIo(e))
            })?;
            if metadata.is_file() {
                let len = metadata.len();
                sizes.push(len);
                sources.push(Source::File {
                    file,
                    name: name.to_owned(),
                    len,
                });
            } else if metadata.is_dir() {
                drop(file);
                let parent = path
                    .parent()
                    .filter(|p| !p.as_os_str().is_empty())
                    .map(Path::to_path_buf)
                    .unwrap_or_else(|| PathBuf::from("."));
                let mut entries = 0usize;
                let est = walk_dir_size(path, 0, &mut entries, cancelled)?.max(1);
                sizes.push(est);
                sources.push(Source::Directory {
                    parent,
                    name: name.to_owned(),
                    est_bytes: est,
                });
            } else {
                return Err(Error::UploadNotFile);
            }
        }
        check(cancelled, Instant::now())?;
        let total = total_size(sizes)?;
        Ok((sources, total))
    }

    fn resolve_dest_snippet(destination: &DeliveryDestination) -> String {
        match destination {
            DeliveryDestination::Inbox => {
                r#"home=$(CDPATH= cd -P -- "${HOME:-}" && pwd -P) || exit 1
dest="${home%/}/sheprd-inbox"
mkdir -p -- "$dest" || exit 1
dest=$(CDPATH= cd -P -- "$dest" && pwd -P) || exit 1"#
                    .to_owned()
            }
            DeliveryDestination::Directory(dir) => format!(
                r#"raw={dir}
case "$raw" in
  "~") raw="${{HOME:-}}" ;;
  "~/"*) raw="${{HOME%/}}/${{raw#~/}}" ;;
esac
dest=$(CDPATH= cd -P -- "$raw" && pwd -P) || exit 1"#,
                dir = quote(dir)
            ),
        }
    }

    fn receive_file_command(destination: &DeliveryDestination, name: &str, len: u64) -> String {
        let (stem, ext) = split_keep_both(name, false);
        let umask_line = if name.starts_with('.') {
            "umask 077"
        } else {
            "umask 022"
        };
        shell(&format!(
            r#"{umask_line}
part=
complete=0
trap 'if [ "$complete" != 1 ] && [ -n "$part" ]; then rm -f -- "$part"; fi' 0
trap 'exit 1' HUP INT TERM
{resolve}
part=$(mktemp "${{dest%/}}/.sheprd-part.XXXXXXXXXXXX") || exit 1
printf 'sheprd-deliver-ready:1\n%s\n' "$dest" || exit 1
cat > "$part" || exit 1
bytes=$(wc -c < "$part" | tr -d '[:space:]') || exit 1
[ "$bytes" = {len} ] || exit 1
name={name}
stem={stem}
ext={ext}
n=1
final=
while [ "$n" -le 999 ]; do
  if [ "$n" -eq 1 ]; then
    cand="${{dest%/}}/$name"
  else
    cand="${{dest%/}}/$stem ($n)$ext"
  fi
  if ln -- "$part" "$cand" 2>/dev/null; then
    rm -f -- "$part"
    final="$cand"
    break
  fi
  if [ ! -e "$cand" ] && [ ! -L "$cand" ]; then
    if mv -- "$part" "$cand" 2>/dev/null; then
      final="$cand"
      break
    fi
  fi
  n=$((n + 1))
done
[ -n "$final" ] || exit 1
printf 'sheprd-deliver-complete:1\n%s\n' "$final" || exit 1
complete=1
"#,
            resolve = resolve_dest_snippet(destination),
            name = quote(name),
            stem = quote(stem),
            ext = quote(ext),
        ))
    }

    fn receive_dir_command(destination: &DeliveryDestination, name: &str) -> String {
        shell(&format!(
            r#"stage=
complete=0
trap 'if [ "$complete" != 1 ] && [ -n "$stage" ]; then rm -rf -- "$stage"; fi' 0
trap 'exit 1' HUP INT TERM
{resolve}
stage=$(mktemp -d "${{dest%/}}/.sheprd-part.XXXXXXXXXXXX") || exit 1
printf 'sheprd-deliver-ready:1\n%s\n' "$dest" || exit 1
tar -xzf - -C "$stage" || exit 1
cat >/dev/null 2>&1 || true
name={name}
[ -d "$stage/$name" ] || exit 1
n=1
final=
while [ "$n" -le 999 ]; do
  if [ "$n" -eq 1 ]; then
    cand="${{dest%/}}/$name"
  else
    cand="${{dest%/}}/$name ($n)"
  fi
  if [ ! -e "$cand" ] && [ ! -L "$cand" ]; then
    if mv -- "$stage/$name" "$cand" 2>/dev/null; then
      rmdir -- "$stage" 2>/dev/null || true
      final="$cand"
      break
    fi
  fi
  n=$((n + 1))
done
[ -n "$final" ] || exit 1
printf 'sheprd-deliver-complete:1\n%s\n' "$final" || exit 1
complete=1
"#,
            resolve = resolve_dest_snippet(destination),
            name = quote(name),
        ))
    }

    fn valid_remote_result(dest: &str, path: &str) -> bool {
        if !dest.starts_with('/')
            || !path.starts_with('/')
            || path.len() > LINE_LIMIT
            || path.chars().any(char::is_control)
        {
            return false;
        }
        let prefix = dest.trim_end_matches('/');
        let Some(rest) = path.strip_prefix(prefix) else {
            return false;
        };
        let Some(name) = rest.strip_prefix('/') else {
            return false;
        };
        !name.is_empty() && !name.contains('/') && !matches!(name, "." | "..")
    }

    fn stream_tar(
        parent: &Path,
        name: &str,
        stream: &mut UnixStream,
        cancelled: &AtomicBool,
        last: &mut Instant,
        mut on_bytes: impl FnMut(u64),
    ) -> Result<()> {
        let mut tar_cmd = crate::new_command("tar");
        tar_cmd
            .env("COPYFILE_DISABLE", "1")
            .args(["-Hczf", "-", "-C"])
            .arg(parent)
            .arg("--")
            .arg(name)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut tar_child = ChildGuard(tar_cmd.spawn().map_err(Error::UploadIo)?);
        let mut stdout = tar_child.0.stdout.take().ok_or(Error::UploadResponse)?;
        let mut buffer = [0u8; CHUNK];
        loop {
            check(cancelled, *last)?;
            match stdout.read(&mut buffer) {
                Ok(0) => break,
                Ok(n) => {
                    *last = Instant::now();
                    write_bytes(stream, &buffer[..n], cancelled, last, &mut on_bytes)?;
                }
                Err(e) if retry(&e) => std::thread::sleep(POLL),
                Err(e) => return Err(Error::UploadIo(e)),
            }
        }
        let status = tar_child.0.wait().map_err(Error::UploadIo)?;
        if !status.success() {
            return Err(Error::UploadExit { status });
        }
        Ok(())
    }

    pub(super) fn deliver(
        paths: &[PathBuf],
        destination: &DeliveryDestination,
        cancelled: &AtomicBool,
        mut progress: impl FnMut(u64, u64),
        mut command: impl FnMut(&str) -> Result<Command>,
    ) -> Result<Vec<String>> {
        let (sources, total) = prepare(paths, cancelled)?;
        let mut sent = 0u64;
        progress(0, total);
        let mut delivered = Vec::with_capacity(sources.len());
        for source in sources {
            check(cancelled, Instant::now())?;
            let mut last = Instant::now();
            match source {
                Source::File {
                    mut file,
                    name,
                    len,
                } => {
                    let script = receive_file_command(destination, &name, len);
                    let (mut stream, mut child) = spawn(command(&script)?)?;
                    if line(&mut stream, cancelled, &mut last)? != "sheprd-deliver-ready:1" {
                        return Err(Error::UploadResponse);
                    }
                    let dest = line(&mut stream, cancelled, &mut last)?;
                    copy(&mut file, &mut stream, len, cancelled, &mut last, |n| {
                        sent = sent.saturating_add(n);
                        progress(sent.min(total), total);
                    })?;
                    check(cancelled, last)?;
                    stream.shutdown(Shutdown::Write).map_err(Error::UploadIo)?;
                    if line(&mut stream, cancelled, &mut last)? != "sheprd-deliver-complete:1" {
                        return Err(Error::UploadResponse);
                    }
                    let final_path = line(&mut stream, cancelled, &mut last)?;
                    if !valid_remote_result(&dest, &final_path) {
                        return Err(Error::UploadResponse);
                    }
                    finish(&mut stream, &mut child, cancelled, last)?;
                    delivered.push(final_path);
                }
                Source::Directory {
                    parent,
                    name,
                    est_bytes,
                } => {
                    let script = receive_dir_command(destination, &name);
                    let (mut stream, mut child) = spawn(command(&script)?)?;
                    if line(&mut stream, cancelled, &mut last)? != "sheprd-deliver-ready:1" {
                        return Err(Error::UploadResponse);
                    }
                    let dest = line(&mut stream, cancelled, &mut last)?;
                    let start_sent = sent;
                    let ceiling = start_sent.saturating_add(est_bytes).min(total);
                    let mut streamed = 0u64;
                    stream_tar(&parent, &name, &mut stream, cancelled, &mut last, |n| {
                        streamed = streamed.saturating_add(n);
                        let shown = start_sent.saturating_add(streamed).min(ceiling);
                        progress(shown, total);
                    })?;
                    check(cancelled, last)?;
                    stream.shutdown(Shutdown::Write).map_err(Error::UploadIo)?;
                    if line(&mut stream, cancelled, &mut last)? != "sheprd-deliver-complete:1" {
                        return Err(Error::UploadResponse);
                    }
                    let final_path = line(&mut stream, cancelled, &mut last)?;
                    if !valid_remote_result(&dest, &final_path) {
                        return Err(Error::UploadResponse);
                    }
                    finish(&mut stream, &mut child, cancelled, last)?;
                    sent = start_sent.saturating_add(est_bytes).min(total);
                    progress(sent, total);
                    delivered.push(final_path);
                }
            }
        }
        check(cancelled, Instant::now())?;
        Ok(delivered)
    }

    #[cfg(test)]
    #[allow(clippy::unwrap_used, clippy::expect_used)]
    mod tests {
        include!("tests/deliver.rs");
    }
}
