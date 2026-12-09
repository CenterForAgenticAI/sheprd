//! Paths confined to a root, and private files replaced whole: no `..`, no
//! symlinks on the way, an exclusive `0600` temporary file, fsync, rename.

use super::Error;
use std::{
    fs,
    io::{ErrorKind, Write as _},
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

/// `relative` under `root`, refusing a root that is a symlink, any existing
/// component that is one, and any component that leaves the root.
pub fn resolve_safe_path(root: &Path, relative: &Path) -> Result<PathBuf, Error> {
    refuse_symlink(root)?;
    let mut current = root.to_path_buf();
    for component in relative.components() {
        match component {
            Component::Normal(part) => {
                current.push(part);
                refuse_symlink(&current)?;
            }
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(Error::PathEscapesRoot);
            }
        }
    }
    Ok(current)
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

pub(super) fn refuse_symlink(path: &Path) -> Result<(), Error> {
    if let Ok(meta) = fs::symlink_metadata(path)
        && meta.file_type().is_symlink()
    {
        return Err(Error::SymlinkRefused {
            path: path.to_path_buf(),
        });
    }
    Ok(())
}

/// Refuses `path` when it exists as anything but a regular file.
pub(super) fn refuse_non_file(path: &Path) -> Result<(), Error> {
    refuse_symlink(path)?;
    match fs::symlink_metadata(path) {
        Ok(meta) if !meta.is_file() => Err(Error::NotFile {
            path: path.to_path_buf(),
        }),
        _ => Ok(()),
    }
}

/// Replaces `path` with `bytes` in a new `0600` file, creating its parent
/// directories. A symlink at `path` is refused, before and after writing.
pub(super) fn replace_private(path: &Path, bytes: &[u8]) -> Result<(), Error> {
    let parent = path.parent().ok_or(Error::InvalidDestination)?;
    fs::create_dir_all(parent).map_err(|source| Error::Write {
        path: parent.to_path_buf(),
        source,
    })?;
    refuse_non_file(path)?;
    let (tmp_path, mut file) = create_exclusive_private_temp(parent)?;
    let written = (|| -> Result<(), Error> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            file.set_permissions(fs::Permissions::from_mode(0o600))
                .map_err(|source| Error::Write {
                    path: tmp_path.clone(),
                    source,
                })?;
        }
        file.write_all(bytes)
            .and_then(|_| file.sync_all())
            .map_err(|source| Error::Write {
                path: tmp_path.clone(),
                source,
            })?;
        drop(file);
        refuse_non_file(path)?;
        fs::rename(&tmp_path, path).map_err(|source| Error::Write {
            path: path.to_path_buf(),
            source,
        })
    })();
    if written.is_err() {
        let _ = fs::remove_file(&tmp_path);
    }
    written
}

/// Deletes the regular file at `path`: false when there was none.
pub(super) fn remove_regular(path: &Path) -> Result<bool, Error> {
    refuse_non_file(path)?;
    match fs::remove_file(path) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(source) => Err(Error::Write {
            path: path.to_path_buf(),
            source,
        }),
    }
}

/// Creates a brand-new private (`0600`) temporary file inside `parent` using
/// `create_new(true)` (`O_CREAT | O_EXCL`), preventing symlink swaps and
/// pre-existing mode inheritance.
fn create_exclusive_private_temp(parent: &Path) -> Result<(PathBuf, fs::File), Error> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let pid = std::process::id();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());

    for _ in 0..16 {
        let seq = NEXT.fetch_add(1, Ordering::Relaxed);
        let candidate = parent.join(format!(".sheprd-vault-{pid}-{nanos}-{seq}.tmp"));
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            options.mode(0o600);
        }
        match options.open(&candidate) {
            Ok(file) => return Ok((candidate, file)),
            Err(err) if err.kind() == ErrorKind::AlreadyExists => continue,
            Err(source) => {
                return Err(Error::Write {
                    path: candidate,
                    source,
                });
            }
        }
    }
    Err(Error::Write {
        path: parent.to_path_buf(),
        source: std::io::Error::new(
            ErrorKind::AlreadyExists,
            "could not allocate unique temporary file",
        ),
    })
}
