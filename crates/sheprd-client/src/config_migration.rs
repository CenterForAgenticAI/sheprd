//! Automatic migration of Sheprd's own configuration files from the legacy
//! `<config_root>/herdr/` directory to `<config_root>/sheprd/`.
//!
//! Upstream Herdr's own files (`config.toml`, daemon sockets, `sessions/`, and
//! `themes/`) stay in `<config_root>/herdr/`. Only entries owned by Sheprd are
//! moved, and nothing in `<config_root>/sheprd/` is ever overwritten.

use crate::local_path::{self, PathError};
use std::{
    fs,
    io::{self, ErrorKind, Read, Write},
    path::{Path, PathBuf},
};

/// Upper bound matching `sheprd_credentials::LIMIT`.
const MAX_CREDENTIAL_BYTES: u64 = 64 * 1024;
/// Maximum directory depth when copying across filesystems.
const MAX_COPY_DEPTH: usize = 32;

/// Fixed private credential filenames stored beside the GUI config.
const CREDENTIAL_FILES: &[&str] = &[
    // keep-sorted start
    "azure-client-secret",
    "azure-devops-credentials",
    "boat-api-key",
    "boxd-api-key",
    "coder-client-secret",
    "coder-credentials",
    "daytona-api-key",
    "github-credentials",
    "gitlab-credentials",
    "opensandbox-api-key",
    "sprites-api-token",
    // keep-sorted end
];

/// Prefix for per-host, additional, and enterprise GitHub credential files.
const GITHUB_CREDENTIAL_PREFIX: &str = "github-credentials-";

/// Creates `dir` and any missing parent directories. On Unix, a newly created
/// final directory receives `0o700` permissions so private credential files
/// placed inside it satisfy ownership and non-group/world-writable checks even
/// under a permissive umask. An existing directory keeps its permissions.
pub fn create_config_dir(dir: &Path) -> io::Result<()> {
    if let Some(parent) = dir.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        let mut builder = fs::DirBuilder::new();
        builder.mode(0o700);
        match builder.create(dir) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == ErrorKind::AlreadyExists && dir.is_dir() => Ok(()),
            Err(error) => Err(error),
        }
    }
    #[cfg(not(unix))]
    {
        fs::create_dir_all(dir)
    }
}

/// Moves `src` to `dst` if `src` exists and `dst` does not exist (including
/// dangling symlinks). Returns `Ok(true)` if an entry was moved.
///
/// Uses an atomic rename when both paths live on the same filesystem, falling
/// back to a durable copy-and-remove when moving across filesystems (`EXDEV`).
pub fn move_entry(src: &Path, dst: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(dst) {
        Ok(_) => return Ok(false),
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    let src_meta = match fs::symlink_metadata(src) {
        Ok(meta) => meta,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error),
    };
    let parent = dst
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    create_config_dir(parent)?;
    match fs::rename(src, dst) {
        Ok(()) => {
            sync_dir(parent);
            return Ok(true);
        }
        Err(error) if error.kind() == ErrorKind::CrossesDevices => {}
        Err(error) => return Err(error),
    }
    move_cross_device(src, dst, &src_meta, parent)?;
    sync_dir(parent);
    Ok(true)
}

/// Moves `old_dir/name` to `new_dir/name` if absent in `new_dir`.
pub fn migrate_entry(old_dir: &Path, new_dir: &Path, name: &str) -> io::Result<bool> {
    move_entry(&old_dir.join(name), &new_dir.join(name))
}

/// Moves a single private credential file `old_dir/name` to `new_dir/name` if
/// it is a regular file within the credential size limit and `new_dir/name`
/// does not exist. Symlinks and directories are skipped.
pub fn migrate_credential_file(old_dir: &Path, new_dir: &Path, name: &str) -> io::Result<bool> {
    let src = old_dir.join(name);
    let dst = new_dir.join(name);
    match fs::symlink_metadata(&dst) {
        Ok(_) => return Ok(false),
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    let meta = match fs::symlink_metadata(&src) {
        Ok(meta) => meta,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error),
    };
    if !meta.file_type().is_file() || meta.len() > MAX_CREDENTIAL_BYTES {
        return Ok(false);
    }
    create_config_dir(new_dir)?;
    match fs::rename(&src, &dst) {
        Ok(()) => {
            sync_dir(new_dir);
            return Ok(true);
        }
        Err(error) if error.kind() == ErrorKind::CrossesDevices => {}
        Err(error) => return Err(error),
    }
    copy_file_noclobber(&src, &dst, new_dir, Some(MAX_CREDENTIAL_BYTES))?;
    sync_dir(new_dir);
    fs::remove_file(&src)?;
    Ok(true)
}

/// Migrates all known Sheprd credential files from `old_dir` to `new_dir`.
/// Failures are logged and do not block migrating remaining entries.
pub fn migrate_all_credentials(old_dir: &Path, new_dir: &Path) {
    if !old_dir.is_dir() {
        return;
    }
    for &name in CREDENTIAL_FILES {
        if let Err(error) = migrate_credential_file(old_dir, new_dir, name) {
            tracing::warn!(%error, file = name, "Could not migrate legacy credential file");
        }
    }
    let Ok(entries) = fs::read_dir(old_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if !name.starts_with(GITHUB_CREDENTIAL_PREFIX) {
            continue;
        }
        if let Err(error) = migrate_credential_file(old_dir, new_dir, &name) {
            tracing::warn!(%error, file = name, "Could not migrate legacy GitHub credential file");
        }
    }
}

/// Migrates Sheprd's non-TOML support entries (`gpui-mods`, `chat-prompts`,
/// `chat-system-prompt.md`, and private credential files) from `old_dir` to
/// `new_dir`. Failures are logged and never block startup.
pub fn migrate_support_files(old_dir: &Path, new_dir: &Path) {
    if !old_dir.is_dir() {
        return;
    }
    for name in ["gpui-mods", "chat-prompts", "chat-system-prompt.md"] {
        if let Err(error) = migrate_entry(old_dir, new_dir, name) {
            tracing::warn!(%error, entry = name, "Could not migrate legacy config entry");
        }
    }
    migrate_all_credentials(old_dir, new_dir);
}

/// Migrates `chat-prompts` and `chat-system-prompt.md` from `<root>/herdr/`
/// into `dir`'s parent (`<root>/sheprd/`) when `dir` is `<root>/sheprd/chat-prompts`.
pub fn migrate_chat_prompts(dir: &Path) {
    let Some(parent) = dir.parent() else {
        return;
    };
    let Some(legacy_dir) = local_path::legacy_config_dir_for(parent) else {
        return;
    };
    if !legacy_dir.is_dir() {
        return;
    }
    for name in ["chat-prompts", "chat-system-prompt.md"] {
        if let Err(error) = migrate_entry(&legacy_dir, parent, name) {
            tracing::warn!(%error, entry = name, "Could not migrate legacy chat prompts");
        }
    }
}

/// Returns Sheprd's configuration directory (`<config_root>/sheprd`), creating
/// it privately when needed and migrating `file_name` from `<config_root>/herdr`
/// if it is still there.
pub fn prepare_credential_dir(file_name: Option<&str>) -> Result<PathBuf, PathError> {
    let dir = local_path::config_dir()?;
    if let Some(name) = file_name
        && let Some(legacy) = local_path::legacy_config_dir_for(&dir)
        && let Err(error) = migrate_credential_file(&legacy, &dir, name)
    {
        tracing::warn!(%error, file = name, "Could not migrate legacy credential file");
    }
    if let Err(error) = create_config_dir(&dir) {
        tracing::warn!(%error, dir = %dir.display(), "Could not create config directory");
    }
    Ok(dir)
}

fn move_cross_device(
    src: &Path,
    dst: &Path,
    src_meta: &fs::Metadata,
    dst_parent: &Path,
) -> io::Result<()> {
    let file_type = src_meta.file_type();
    if file_type.is_symlink() {
        copy_symlink(src, dst)?;
        fs::remove_file(src)?;
        return Ok(());
    }
    if file_type.is_file() {
        copy_file_noclobber(src, dst, dst_parent, None)?;
        fs::remove_file(src)?;
        return Ok(());
    }
    if file_type.is_dir() {
        let staging = tempfile::Builder::new()
            .prefix(".migrate-")
            .tempdir_in(dst_parent)?;
        copy_dir_recursive(src, staging.path(), 0)?;
        let staged_path = staging.keep();
        if let Err(error) = fs::rename(&staged_path, dst) {
            let _ = fs::remove_dir_all(&staged_path);
            return Err(error);
        }
        fs::remove_dir_all(src)?;
    }
    Ok(())
}

fn copy_file_noclobber(
    src: &Path,
    dst: &Path,
    dst_parent: &Path,
    limit: Option<u64>,
) -> io::Result<()> {
    let mut reader = fs::File::open(src)?;
    // NamedTempFile creates a 0o600 file on Unix, keeping credentials private.
    let mut temp = tempfile::NamedTempFile::new_in(dst_parent)?;
    if let Some(max) = limit {
        let mut bytes = Vec::new();
        reader.take(max + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > max {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "credential file exceeds size limit",
            ));
        }
        temp.write_all(&bytes)?;
    } else {
        io::copy(&mut reader, &mut temp)?;
    }
    temp.as_file().sync_all()?;
    temp.persist_noclobber(dst).map_err(|error| error.error)?;
    Ok(())
}

fn copy_symlink(src: &Path, dst: &Path) -> io::Result<()> {
    let target = fs::read_link(src)?;
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&target, dst)
    }
    #[cfg(windows)]
    {
        if fs::metadata(src).is_ok_and(|meta| meta.is_dir()) {
            std::os::windows::fs::symlink_dir(&target, dst)
        } else {
            std::os::windows::fs::symlink_file(&target, dst)
        }
    }
}

fn copy_dir_recursive(src: &Path, dst: &Path, depth: usize) -> io::Result<()> {
    if depth >= MAX_COPY_DEPTH {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "directory nesting exceeds migration limit",
        ));
    }
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let src_path = entry.path();
        let dst_path = dst.join(entry.file_name());
        let file_type = entry.file_type()?;
        if file_type.is_symlink() {
            copy_symlink(&src_path, &dst_path)?;
        } else if file_type.is_dir() {
            fs::create_dir(&dst_path)?;
            copy_dir_recursive(&src_path, &dst_path, depth + 1)?;
        } else if file_type.is_file() {
            fs::copy(&src_path, &dst_path)?;
        }
    }
    Ok(())
}

fn sync_dir(dir: &Path) {
    #[cfg(unix)]
    if let Ok(handle) = fs::File::open(dir) {
        let _ = handle.sync_all();
    }
    #[cfg(not(unix))]
    let _ = dir;
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;
