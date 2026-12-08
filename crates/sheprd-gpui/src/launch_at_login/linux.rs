//! Linux **Launch at login**: a freedesktop XDG Autostart desktop entry at
//! `$XDG_CONFIG_HOME/autostart/org.sheprd.Sheprd.desktop` (falling back to
//! `~/.config/autostart/org.sheprd.Sheprd.desktop`).
//!
//! All directory and file operations open `autostart` and the desktop entry
//! with `O_NOFOLLOW` relative to verified directory descriptors so symlinks
//! and non-regular files are never followed or overwritten.

use super::{Error, State};
use rustix::{
    fd::OwnedFd,
    fs::{
        Access, AtFlags, CWD, FileType, Mode, OFlags, accessat, mkdirat, open, openat, renameat,
        statat, unlinkat,
    },
    io::Errno,
};
use sheprd_client::local_path::PathError;
use std::{
    ffi::OsString,
    fs::{self, File},
    io::{self, Read, Write},
    os::unix::fs::PermissionsExt as _,
    path::{Path, PathBuf},
};

const AUTOSTART_DIR: &str = "autostart";
const DESKTOP_ENTRY: &str = "org.sheprd.Sheprd.desktop";
const COMMAND_NAME: &str = "sheprd";
const NIX_STORE_PREFIX: &str = "/nix/store";
/// Upper bound on a desktop entry read; valid files are a few hundred bytes.
const MAX_ENTRY_BYTES: u64 = 64 * 1024;

/// Characters that require quoting an `Exec=` argument per the freedesktop
/// Desktop Entry Specification.
const EXEC_RESERVED: &[char] = &[
    ' ', '\t', '\n', '"', '\'', '\\', '>', '<', '~', '|', '&', ';', '$', '*', '?', '#', '(', ')',
    '`',
];

/// Filesystem access: call off the UI thread.
pub(super) fn state() -> Result<State, Error> {
    let config_root = autostart_config_root()?;
    state_in(&config_root)
}

/// Writes or removes the autostart desktop entry. Filesystem access: call off
/// the UI thread.
pub(super) fn set(enabled: bool) -> Result<(), Error> {
    let config_root = autostart_config_root()?;
    let executable = if enabled {
        Some(resolve_executable()?)
    } else {
        None
    };
    set_in(&config_root, executable.as_deref())
}

/// Resolves the desktop session's XDG config root directly from the process
/// environment (`XDG_CONFIG_HOME`, falling back to `$HOME/.config`).
///
/// Unlike Sheprd's own config files, XDG Autostart must NOT use
/// `sheprd_client::local_var`'s adopted login-shell `XDG_CONFIG_HOME`: the
/// desktop session manager reads the desktop environment (or `~/.config`), not
/// shell profiles, so writing to a shell-only `XDG_CONFIG_HOME` would leave
/// the entry invisible at login.
fn autostart_config_root() -> Result<PathBuf, PathError> {
    autostart_config_root_with(|name| std::env::var_os(name))
}

fn autostart_config_root_with(
    var: impl Fn(&str) -> Option<OsString>,
) -> Result<PathBuf, PathError> {
    let get = |name| var(name).filter(|value| !value.is_empty());
    if let Some(value) = get("XDG_CONFIG_HOME") {
        let path = PathBuf::from(value);
        if path.is_absolute() {
            return Ok(path);
        }
        return Err(PathError::RelativeConfigRoot);
    }
    let home = get("HOME")
        .map(PathBuf::from)
        .ok_or(PathError::MissingHome)?;
    Ok(home.join(".config"))
}

fn resolve_executable() -> Result<PathBuf, Error> {
    resolve_executable_with(
        std::env::var_os("APPIMAGE"),
        std::env::args_os().next(),
        std::env::var_os("PATH"),
        std::env::var_os("HOME"),
        std::env::current_exe,
    )
}

fn is_executable_file(path: &Path) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    meta.is_file()
        && meta.permissions().mode() & 0o111 != 0
        && accessat(CWD, path, Access::EXEC_OK, AtFlags::EACCESS).is_ok()
}

/// Resolves the command to write to `Exec=`.
///
/// - Prefers `$APPIMAGE` when running from an AppImage (where `/proc/self/exe`
///   points inside an ephemeral FUSE mount).
/// - For Nix installs (`/nix/store/...`), avoids pinning a version-specific
///   store path that goes stale or gets garbage-collected after upgrades: uses
///   the stable absolute non-store executable found on `PATH`, via `argv[0]`,
///   or at `$HOME/.nix-profile/bin/sheprd`, falling back to `sheprd`.
/// - Otherwise returns `current_exe()`.
fn resolve_executable_with(
    appimage: Option<OsString>,
    argv0: Option<OsString>,
    path_env: Option<OsString>,
    home_env: Option<OsString>,
    current_exe: impl FnOnce() -> io::Result<PathBuf>,
) -> Result<PathBuf, Error> {
    if let Some(path) = appimage
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .filter(|path| path.is_absolute() && is_executable_file(path))
    {
        return Ok(path);
    }
    let exe = current_exe().map_err(Error::CurrentExe)?;
    if exe.starts_with(NIX_STORE_PREFIX) {
        return Ok(resolve_nix_command(argv0, path_env, home_env));
    }
    Ok(exe)
}

fn resolve_nix_command(
    argv0: Option<OsString>,
    path_env: Option<OsString>,
    home_env: Option<OsString>,
) -> PathBuf {
    if let Some(path_env) = path_env {
        for dir in std::env::split_paths(&path_env) {
            if !dir.is_absolute() || dir.starts_with(NIX_STORE_PREFIX) {
                continue;
            }
            let candidate = dir.join(COMMAND_NAME);
            if is_executable_file(&candidate) {
                return candidate;
            }
        }
    }
    if let Some(path) = argv0
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .filter(|path| {
            path.is_absolute() && !path.starts_with(NIX_STORE_PREFIX) && is_executable_file(path)
        })
    {
        return path;
    }
    if let Some(profile_bin) = home_env
        .filter(|value| !value.is_empty())
        .map(|home| {
            PathBuf::from(home)
                .join(".nix-profile/bin")
                .join(COMMAND_NAME)
        })
        .filter(|path| is_executable_file(path))
    {
        return profile_bin;
    }
    PathBuf::from(COMMAND_NAME)
}

/// Quotes a single `Exec=` argument per the freedesktop Desktop Entry
/// Specification, applying both `Exec` quoting and general desktop-entry
/// string escaping so parsers recover the exact literal path.
fn quote_exec_arg(arg: &str) -> String {
    let needs_quotes = arg.is_empty() || arg.contains(EXEC_RESERVED);
    let mut out = String::with_capacity(arg.len() + if needs_quotes { 2 } else { 0 });
    if needs_quotes {
        out.push('"');
        for ch in arg.chars() {
            match ch {
                // Desktop-entry string unescaping runs before Exec unquoting,
                // so each backslash inside quotes is doubled first.
                '"' => out.push_str(r#"\\""#),
                '`' => out.push_str(r"\\`"),
                '$' => out.push_str(r"\\$"),
                '\\' => out.push_str(r"\\\\"),
                '%' => out.push_str("%%"),
                _ => out.push(ch),
            }
        }
        out.push('"');
    } else {
        for ch in arg.chars() {
            if ch == '%' {
                out.push_str("%%");
            } else {
                out.push(ch);
            }
        }
    }
    out
}

/// Renders the XDG Autostart `.desktop` file for `executable`.
fn desktop_entry(executable: &Path) -> Result<String, Error> {
    let Some(raw) = executable.to_str() else {
        return Err(Error::InvalidExecutablePath {
            path: executable.to_path_buf(),
        });
    };
    if raw.is_empty() || raw.chars().any(char::is_control) {
        return Err(Error::InvalidExecutablePath {
            path: executable.to_path_buf(),
        });
    }
    let exec = quote_exec_arg(raw);
    Ok(format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=Sheprd\n\
         Exec={exec}\n\
         Icon=sheprd\n\
         Terminal=false\n\
         X-GNOME-Autostart-enabled=true\n"
    ))
}

/// Determines whether an existing `.desktop` file enables autostart.
///
/// Follows the freedesktop XDG Autostart specification: `Hidden=true` or
/// `X-GNOME-Autostart-enabled=false` inside `[Desktop Entry]` disables the
/// entry; missing `[Desktop Entry]` is treated as off.
fn parse_state(contents: &str) -> State {
    let contents = contents.strip_prefix('\u{feff}').unwrap_or(contents);
    let mut saw_desktop_entry = false;
    let mut in_desktop_entry = false;
    let mut hidden = false;
    let mut gnome_enabled = true;

    for raw_line in contents.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            in_desktop_entry = line == "[Desktop Entry]";
            saw_desktop_entry |= in_desktop_entry;
            continue;
        }
        if !in_desktop_entry {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        match key.trim() {
            "Hidden" => hidden = value.trim().eq_ignore_ascii_case("true"),
            "X-GNOME-Autostart-enabled" => {
                gnome_enabled = !value.trim().eq_ignore_ascii_case("false");
            }
            _ => {}
        }
    }

    if saw_desktop_entry && !hidden && gnome_enabled {
        State::On
    } else {
        State::Off
    }
}

/// Removes an uncommitted temporary file if writing or renaming fails.
struct TempGuard<'a> {
    dir: &'a OwnedFd,
    name: String,
    armed: bool,
}

impl Drop for TempGuard<'_> {
    fn drop(&mut self) {
        if self.armed {
            let _ = unlinkat(self.dir, &self.name, AtFlags::empty());
        }
    }
}

fn open_existing_autostart_dir(
    autostart_dir: &Path,
    operation: &'static str,
    entry_path: &Path,
) -> Result<Option<OwnedFd>, Error> {
    let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    match open(autostart_dir, flags, Mode::empty()) {
        Ok(fd) => Ok(Some(fd)),
        Err(Errno::NOENT) => Ok(None),
        Err(Errno::LOOP | Errno::NOTDIR) => Err(Error::UnsafePath {
            path: autostart_dir.to_path_buf(),
        }),
        Err(source) => Err(Error::Autostart {
            operation,
            path: entry_path.to_path_buf(),
            source: source.into(),
        }),
    }
}

fn state_in(config_root: &Path) -> Result<State, Error> {
    let autostart_dir = config_root.join(AUTOSTART_DIR);
    let entry_path = autostart_dir.join(DESKTOP_ENTRY);
    let Some(dir_fd) = open_existing_autostart_dir(&autostart_dir, "read", &entry_path)? else {
        return Ok(State::Off);
    };

    // O_NONBLOCK prevents hanging if a FIFO is placed at the entry path.
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    let file_fd = match openat(&dir_fd, DESKTOP_ENTRY, flags, Mode::empty()) {
        Ok(fd) => fd,
        Err(Errno::NOENT) => return Ok(State::Off),
        Err(Errno::LOOP) => return Err(Error::UnsafePath { path: entry_path }),
        Err(source) => {
            return Err(Error::Autostart {
                operation: "read",
                path: entry_path,
                source: source.into(),
            });
        }
    };

    let file = File::from(file_fd);
    let metadata = file.metadata().map_err(|source| Error::Autostart {
        operation: "read",
        path: entry_path.clone(),
        source,
    })?;
    if !metadata.is_file() {
        return Err(Error::UnsafePath { path: entry_path });
    }

    let mut bytes = Vec::new();
    file.take(MAX_ENTRY_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|source| Error::Autostart {
            operation: "read",
            path: entry_path.clone(),
            source,
        })?;
    if bytes.len() as u64 > MAX_ENTRY_BYTES {
        return Err(Error::Autostart {
            operation: "read",
            path: entry_path,
            source: io::Error::new(
                io::ErrorKind::InvalidData,
                "autostart desktop entry exceeds size limit",
            ),
        });
    }
    let contents = String::from_utf8(bytes).map_err(|source| Error::Autostart {
        operation: "read",
        path: entry_path,
        source: io::Error::new(io::ErrorKind::InvalidData, source),
    })?;
    Ok(parse_state(&contents))
}

fn set_in(config_root: &Path, executable: Option<&Path>) -> Result<(), Error> {
    let autostart_dir = config_root.join(AUTOSTART_DIR);
    let entry_path = autostart_dir.join(DESKTOP_ENTRY);

    match executable {
        Some(exe) => write_entry(config_root, &autostart_dir, &entry_path, exe),
        None => remove_entry(&autostart_dir, &entry_path),
    }
}

fn ensure_regular_or_absent(
    dir_fd: &OwnedFd,
    entry_path: &Path,
    operation: &'static str,
) -> Result<bool, Error> {
    match statat(dir_fd, DESKTOP_ENTRY, AtFlags::SYMLINK_NOFOLLOW) {
        Ok(stat) => {
            if FileType::from_raw_mode(stat.st_mode) != FileType::RegularFile {
                return Err(Error::UnsafePath {
                    path: entry_path.to_path_buf(),
                });
            }
            Ok(true)
        }
        Err(Errno::NOENT) => Ok(false),
        Err(source) => Err(Error::Autostart {
            operation,
            path: entry_path.to_path_buf(),
            source: source.into(),
        }),
    }
}

fn write_entry(
    config_root: &Path,
    autostart_dir: &Path,
    entry_path: &Path,
    executable: &Path,
) -> Result<(), Error> {
    let contents = desktop_entry(executable)?;

    fs::create_dir_all(config_root).map_err(|source| Error::AutostartDir {
        path: config_root.to_path_buf(),
        source,
    })?;

    let config_fd = open(
        config_root,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(|source| Error::AutostartDir {
        path: config_root.to_path_buf(),
        source: source.into(),
    })?;

    let dir_mode =
        Mode::RUSR | Mode::WUSR | Mode::XUSR | Mode::RGRP | Mode::XGRP | Mode::ROTH | Mode::XOTH;
    match mkdirat(&config_fd, AUTOSTART_DIR, dir_mode) {
        Ok(()) | Err(Errno::EXIST) => {}
        Err(source) => {
            return Err(Error::AutostartDir {
                path: autostart_dir.to_path_buf(),
                source: source.into(),
            });
        }
    }

    let dir_fd = openat(
        &config_fd,
        AUTOSTART_DIR,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(|source| match source {
        Errno::LOOP | Errno::NOTDIR => Error::UnsafePath {
            path: autostart_dir.to_path_buf(),
        },
        _ => Error::AutostartDir {
            path: autostart_dir.to_path_buf(),
            source: source.into(),
        },
    })?;

    ensure_regular_or_absent(&dir_fd, entry_path, "write")?;

    let temp_name = format!(".{DESKTOP_ENTRY}.tmp.{}", uuid::Uuid::new_v4());
    let file_flags =
        OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let file_mode = Mode::RUSR | Mode::WUSR | Mode::RGRP | Mode::ROTH;
    let temp_fd =
        openat(&dir_fd, &temp_name, file_flags, file_mode).map_err(|source| Error::Autostart {
            operation: "write",
            path: entry_path.to_path_buf(),
            source: source.into(),
        })?;

    let mut guard = TempGuard {
        dir: &dir_fd,
        name: temp_name,
        armed: true,
    };

    let mut file = File::from(temp_fd);
    file.write_all(contents.as_bytes())
        .and_then(|()| file.sync_all())
        .map_err(|source| Error::Autostart {
            operation: "write",
            path: entry_path.to_path_buf(),
            source,
        })?;
    drop(file);

    renameat(&dir_fd, &guard.name, &dir_fd, DESKTOP_ENTRY).map_err(|source| Error::Autostart {
        operation: "write",
        path: entry_path.to_path_buf(),
        source: source.into(),
    })?;
    guard.armed = false;
    Ok(())
}

fn remove_entry(autostart_dir: &Path, entry_path: &Path) -> Result<(), Error> {
    let Some(dir_fd) = open_existing_autostart_dir(autostart_dir, "remove", entry_path)? else {
        return Ok(());
    };
    if !ensure_regular_or_absent(&dir_fd, entry_path, "remove")? {
        return Ok(());
    }
    match unlinkat(&dir_fd, DESKTOP_ENTRY, AtFlags::empty()) {
        Ok(()) | Err(Errno::NOENT) => Ok(()),
        Err(source) => Err(Error::Autostart {
            operation: "remove",
            path: entry_path.to_path_buf(),
            source: source.into(),
        }),
    }
}

#[cfg(test)]
mod tests;
