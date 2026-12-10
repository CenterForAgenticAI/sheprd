//! Paths confined to a root, and private files replaced whole: no `..`, no
//! symlinks on the way, an exclusive `0600` temporary file, fsync, rename.
//! On Unix every step works from a handle on the directory that was
//! checked, so a directory swapped for a symlink meanwhile redirects
//! nothing; elsewhere the path is checked again right before each step.

use super::Error;
use std::{
    fs,
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

#[cfg(not(unix))]
mod portable;
#[cfg(unix)]
mod unix;

#[cfg(not(unix))]
pub(super) use portable::Place;
#[cfg(unix)]
pub(super) use unix::Place;

/// How many temporary names are tried before giving up.
const TEMP_TRIES: usize = 16;

/// The names `relative` goes through, the file's own last, refusing any
/// component that leaves the root.
fn names(relative: &Path) -> Result<(Vec<&std::ffi::OsStr>, &std::ffi::OsStr), Error> {
    let mut names = Vec::new();
    for component in relative.components() {
        match component {
            Component::Normal(part) => names.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(Error::PathEscapesRoot);
            }
        }
    }
    let leaf = names.pop().ok_or(Error::InvalidDestination)?;
    Ok((names, leaf))
}

/// Creates `dir` if needed and makes it owner-only (`0700` on Unix),
/// refusing a symlink.
pub fn ensure_private_dir(dir: &Path) -> Result<(), Error> {
    refuse_symlink(dir)?;
    fs::create_dir_all(dir).map_err(|source| Error::Write {
        path: dir.to_path_buf(),
        source,
    })?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700)).map_err(|source| {
            Error::Write {
                path: dir.to_path_buf(),
                source,
            }
        })?;
    }
    Ok(())
}

fn refuse_symlink(path: &Path) -> Result<(), Error> {
    if let Ok(meta) = fs::symlink_metadata(path)
        && meta.file_type().is_symlink()
    {
        return Err(Error::SymlinkRefused {
            path: path.to_path_buf(),
        });
    }
    Ok(())
}

/// A name no other write uses, for a file that is then created exclusively.
fn temp_name() -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos());
    let pid = std::process::id();
    let seq = NEXT.fetch_add(1, Ordering::Relaxed);
    format!(".sheprd-vault-{pid}-{nanos}-{seq}.tmp").into()
}
