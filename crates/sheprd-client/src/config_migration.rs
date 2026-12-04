//! Automatic migration of Sheprd's own configuration files from the legacy
//! `<config_root>/herdr/` directory to `<config_root>/sheprd/`.
//!
//! Upstream Herdr's own files (`config.toml`, daemon sockets, `sessions/`, and
//! `themes/`) stay in `<config_root>/herdr/`. Only entries owned by Sheprd are
//! moved, and nothing in `<config_root>/sheprd/` is ever overwritten.

use crate::local_path::{self, PathError};
use std::{
    fs,
    io::{self, ErrorKind},
    path::{Component, Path, PathBuf},
};

#[cfg(unix)]
use rustix::fs::{AtFlags, Mode, OFlags, open, openat, statat, unlinkat};
#[cfg(any(target_os = "linux", target_os = "macos"))]
use rustix::fs::{CWD, RenameFlags, renameat_with};
#[cfg(unix)]
use rustix::process::geteuid;
#[cfg(unix)]
use std::io::{Read, Write};
#[cfg(unix)]
use std::os::unix::fs::MetadataExt;
#[cfg(unix)]
use zeroize::Zeroizing;

/// Upper bound matching `sheprd_credentials::LIMIT`.
#[cfg(unix)]
const MAX_CREDENTIAL_BYTES: u64 = 64 * 1024;
/// Maximum directory depth when copying across filesystems.
const MAX_COPY_DEPTH: usize = 32;

/// Fixed private credential filenames stored beside the GUI config.
#[cfg(unix)]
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
#[cfg(unix)]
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
/// Relative symlinks whose resolution would change after moving to `dst`'s
/// directory have their targets adjusted so they keep pointing to the same
/// original path. Regular files and directories use an atomic rename when both
/// paths live on the same filesystem, falling back to a durable copy-and-remove
/// when moving across filesystems (`EXDEV`).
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
    let parent = parent_dir(dst);
    create_config_dir(parent)?;
    if src_meta.file_type().is_symlink() {
        return move_symlink(src, dst, parent);
    }
    match rename_noreplace(src, dst) {
        Ok(true) => {
            sync_dir(parent);
            return Ok(true);
        }
        Ok(false) => return Ok(false),
        Err(error) if error.kind() == ErrorKind::CrossesDevices => {}
        Err(error)
            if matches!(
                error.kind(),
                ErrorKind::NotFound | ErrorKind::AlreadyExists | ErrorKind::DirectoryNotEmpty
            ) && fs::symlink_metadata(dst).is_ok() =>
        {
            // Another concurrent migrator already moved this entry into place.
            return Ok(false);
        }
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
/// both directories and the opened source file pass the same ownership,
/// permissions (`0o600`, `nlink == 1`), non-symlink, and size checks enforced
/// by `sheprd-credentials`, and `new_dir/name` does not exist.
///
/// Off Unix, plaintext credential files are not used by `sheprd-credentials`,
/// so this is a no-op returning `Ok(false)`.
#[cfg(not(unix))]
pub fn migrate_credential_file(_old_dir: &Path, _new_dir: &Path, _name: &str) -> io::Result<bool> {
    Ok(false)
}

/// Moves a single private credential file `old_dir/name` to `new_dir/name` if
/// both directories and the opened source file pass the same ownership,
/// permissions (`0o600`, `nlink == 1`), non-symlink, and size checks enforced
/// by `sheprd-credentials`, and `new_dir/name` does not exist.
#[cfg(unix)]
pub fn migrate_credential_file(old_dir: &Path, new_dir: &Path, name: &str) -> io::Result<bool> {
    let old_dir_fd = match open_trusted_dir(old_dir) {
        Ok(dir) => dir,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error),
    };
    let source_file = match openat(
        &old_dir_fd,
        name,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    ) {
        Ok(fd) => fs::File::from(fd),
        Err(rustix::io::Errno::NOENT) => return Ok(false),
        Err(rustix::io::Errno::LOOP) => {
            return Err(io::Error::new(
                ErrorKind::PermissionDenied,
                "refusing to migrate symlinked credential file",
            ));
        }
        Err(error) => return Err(error.into()),
    };
    let metadata = source_file.metadata()?;
    let uid = geteuid().as_raw();
    if !metadata.is_file()
        || metadata.uid() != uid
        || metadata.mode() & 0o777 != 0o600
        || metadata.nlink() != 1
        || metadata.len() > MAX_CREDENTIAL_BYTES
    {
        return Err(io::Error::new(
            ErrorKind::PermissionDenied,
            "refusing to migrate credential file that fails privacy checks",
        ));
    }

    create_config_dir(new_dir)?;
    let new_dir_fd = open_trusted_dir(new_dir)?;
    match statat(&new_dir_fd, name, AtFlags::SYMLINK_NOFOLLOW) {
        Ok(_) => return Ok(false),
        Err(rustix::io::Errno::NOENT) => {}
        Err(error) => return Err(error.into()),
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    match renameat_with(&old_dir_fd, name, &new_dir_fd, name, RenameFlags::NOREPLACE) {
        Ok(()) => {
            let _ = new_dir_fd.sync_all();
            return Ok(true);
        }
        Err(rustix::io::Errno::EXIST) => return Ok(false),
        Err(
            rustix::io::Errno::XDEV
            | rustix::io::Errno::NOSYS
            | rustix::io::Errno::OPNOTSUPP
            | rustix::io::Errno::INVAL,
        ) => {}
        Err(rustix::io::Errno::NOENT)
            if statat(&new_dir_fd, name, AtFlags::SYMLINK_NOFOLLOW).is_ok() =>
        {
            return Ok(false);
        }
        Err(error) => return Err(error.into()),
    }

    // Fallback (cross-device or filesystems without RENAME_NOREPLACE): read
    // from the already-validated file descriptor into a zeroizing buffer and
    // publish via atomic noclobber persist so an existing destination is never
    // overwritten.
    let mut bytes = Zeroizing::new(Vec::with_capacity(metadata.len() as usize));
    source_file
        .take(MAX_CREDENTIAL_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_CREDENTIAL_BYTES {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "credential file exceeds size limit",
        ));
    }
    let mut temp = tempfile::NamedTempFile::new_in(new_dir)?;
    temp.write_all(&bytes)?;
    temp.as_file().sync_all()?;
    let dst = new_dir.join(name);
    match temp.persist_noclobber(&dst) {
        Ok(_) => {}
        Err(error) if error.error.kind() == ErrorKind::AlreadyExists => return Ok(false),
        Err(error) => return Err(error.error),
    }
    let _ = new_dir_fd.sync_all();
    match unlinkat(&old_dir_fd, name, AtFlags::empty()) {
        Ok(()) | Err(rustix::io::Errno::NOENT) => {}
        Err(error) => return Err(error.into()),
    }
    Ok(true)
}

#[cfg(unix)]
fn open_trusted_dir(path: &Path) -> io::Result<fs::File> {
    let dir = fs::File::from(
        open(
            path,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(io::Error::from)?,
    );
    let metadata = dir.metadata()?;
    if metadata.uid() != geteuid().as_raw() || metadata.mode() & 0o022 != 0 {
        return Err(io::Error::new(
            ErrorKind::PermissionDenied,
            "refusing to migrate credentials from or into an untrusted directory",
        ));
    }
    Ok(dir)
}

/// Migrates all known Sheprd credential files from `old_dir` to `new_dir`.
/// Failures are logged and do not block migrating remaining entries.
#[cfg(unix)]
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

#[cfg(not(unix))]
pub fn migrate_all_credentials(_old_dir: &Path, _new_dir: &Path) {}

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

fn move_symlink(src: &Path, dst: &Path, dst_parent: &Path) -> io::Result<bool> {
    let original = fs::read_link(src)?;
    let adjusted = adjusted_symlink_target(parent_dir(src), dst_parent, &original);
    if adjusted == original {
        match rename_noreplace(src, dst) {
            Ok(true) => {
                sync_dir(dst_parent);
                return Ok(true);
            }
            Ok(false) => return Ok(false),
            Err(error) if error.kind() == ErrorKind::CrossesDevices => {}
            Err(error)
                if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::AlreadyExists)
                    && fs::symlink_metadata(dst).is_ok() =>
            {
                return Ok(false);
            }
            Err(error) => return Err(error),
        }
    }
    match create_symlink(&adjusted, src, dst) {
        Ok(()) => {}
        Err(error) if error.kind() == ErrorKind::AlreadyExists => return Ok(false),
        Err(error) => return Err(error),
    }
    sync_dir(dst_parent);
    match fs::remove_file(src) {
        Ok(()) => {}
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    Ok(true)
}

/// Recomputes `target` so a symlink moved from `old_dir` to `new_dir` still
/// resolves to the same path. Absolute targets and relative targets whose
/// resolution from `new_dir` is unchanged are returned as-is.
fn adjusted_symlink_target(old_dir: &Path, new_dir: &Path, target: &Path) -> PathBuf {
    if target.is_absolute() {
        return target.to_path_buf();
    }
    let old_base = fs::canonicalize(old_dir).unwrap_or_else(|_| old_dir.to_path_buf());
    let new_base = fs::canonicalize(new_dir).unwrap_or_else(|_| new_dir.to_path_buf());
    let resolved_old = lexical_normalize(&old_base.join(target));
    let resolved_new = lexical_normalize(&new_base.join(target));
    if resolved_old == resolved_new {
        return target.to_path_buf();
    }
    relative_path(&new_base, &resolved_old).unwrap_or(resolved_old)
}

fn lexical_normalize(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => match normalized.components().next_back() {
                Some(Component::Normal(_)) => {
                    normalized.pop();
                }
                Some(Component::RootDir | Component::Prefix(_)) => {}
                _ => normalized.push(component.as_os_str()),
            },
            _ => normalized.push(component.as_os_str()),
        }
    }
    normalized
}

fn relative_path(from: &Path, to: &Path) -> Option<PathBuf> {
    let from_parts: Vec<Component<'_>> = from.components().collect();
    let to_parts: Vec<Component<'_>> = to.components().collect();
    let common = from_parts
        .iter()
        .zip(&to_parts)
        .take_while(|(a, b)| a == b)
        .count();
    if common == 0 {
        return None;
    }
    let mut result = PathBuf::new();
    for _ in common..from_parts.len() {
        result.push(Component::ParentDir.as_os_str());
    }
    for component in &to_parts[common..] {
        result.push(component.as_os_str());
    }
    if result.as_os_str().is_empty() {
        result.push(Component::CurDir.as_os_str());
    }
    Some(result)
}

fn move_cross_device(
    src: &Path,
    dst: &Path,
    src_meta: &fs::Metadata,
    dst_parent: &Path,
) -> io::Result<()> {
    let file_type = src_meta.file_type();
    if file_type.is_file() {
        copy_file_noclobber(src, dst, dst_parent)?;
        fs::remove_file(src)?;
        return Ok(());
    }
    if file_type.is_dir() {
        let staging = tempfile::Builder::new()
            .prefix(".migrate-")
            .tempdir_in(dst_parent)?;
        let src_root = fs::canonicalize(src).unwrap_or_else(|_| src.to_path_buf());
        copy_dir_recursive(src, staging.path(), &src_root, dst, 0)?;
        let staged_path = staging.keep();
        match rename_noreplace(&staged_path, dst) {
            Ok(true) => {}
            Ok(false) => {
                let _ = fs::remove_dir_all(&staged_path);
                return Ok(());
            }
            Err(error) => {
                let _ = fs::remove_dir_all(&staged_path);
                return Err(error);
            }
        }
        fs::remove_dir_all(src)?;
    }
    Ok(())
}

fn copy_file_noclobber(src: &Path, dst: &Path, dst_parent: &Path) -> io::Result<()> {
    let mut reader = fs::File::open(src)?;
    // NamedTempFile creates a 0o600 file on Unix, keeping copied files private.
    let mut temp = tempfile::NamedTempFile::new_in(dst_parent)?;
    io::copy(&mut reader, &mut temp)?;
    temp.as_file().sync_all()?;
    temp.persist_noclobber(dst).map_err(|error| error.error)?;
    Ok(())
}

fn create_symlink(target: &Path, src_hint: &Path, dst: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        let _ = src_hint;
        std::os::unix::fs::symlink(target, dst)
    }
    #[cfg(windows)]
    {
        if fs::metadata(src_hint).is_ok_and(|meta| meta.is_dir()) {
            std::os::windows::fs::symlink_dir(target, dst)
        } else {
            std::os::windows::fs::symlink_file(target, dst)
        }
    }
}

fn copy_dir_recursive(
    src: &Path,
    staging_dst: &Path,
    src_root: &Path,
    final_dst_root: &Path,
    depth: usize,
) -> io::Result<()> {
    if depth >= MAX_COPY_DEPTH {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "directory nesting exceeds migration limit",
        ));
    }
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let src_path = entry.path();
        let name = entry.file_name();
        let dst_path = staging_dst.join(&name);
        let file_type = entry.file_type()?;
        if file_type.is_symlink() {
            let original = fs::read_link(&src_path)?;
            let target = if original.is_relative() {
                let src_dir = fs::canonicalize(src).unwrap_or_else(|_| src.to_path_buf());
                let resolved = lexical_normalize(&src_dir.join(&original));
                if resolved.starts_with(src_root) {
                    // Internal link within the moved tree stays relative.
                    original
                } else {
                    let rel = src_dir.strip_prefix(src_root).unwrap_or(Path::new(""));
                    let final_dir = final_dst_root.join(rel);
                    adjusted_symlink_target(&src_dir, &final_dir, &original)
                }
            } else {
                original
            };
            create_symlink(&target, &src_path, &dst_path)?;
        } else if file_type.is_dir() {
            fs::create_dir(&dst_path)?;
            copy_dir_recursive(&src_path, &dst_path, src_root, final_dst_root, depth + 1)?;
        } else if file_type.is_file() {
            fs::copy(&src_path, &dst_path)?;
        }
    }
    Ok(())
}

/// Atomically renames `src` to `dst` without overwriting an existing `dst`
/// where the OS provides `RENAME_NOREPLACE`/`RENAME_EXCL` (`Ok(false)` when
/// `dst` already exists). Falls back to `fs::rename` on platforms or
/// filesystems without no-replace rename support.
fn rename_noreplace(src: &Path, dst: &Path) -> io::Result<bool> {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    match renameat_with(CWD, src, CWD, dst, RenameFlags::NOREPLACE) {
        Ok(()) => return Ok(true),
        Err(rustix::io::Errno::EXIST) => return Ok(false),
        Err(rustix::io::Errno::NOSYS | rustix::io::Errno::OPNOTSUPP | rustix::io::Errno::INVAL) => {
        }
        Err(error) => return Err(error.into()),
    }
    fs::rename(src, dst)?;
    Ok(true)
}

fn parent_dir(path: &Path) -> &Path {
    path.parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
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
