//! The fleet's lines in `~/.ssh/authorized_keys`, written the same way by
//! Sheprd's daemon (`ssh_access`) and by this agent:
//!
//! ```text
//! from="127.0.0.1,::1",no-agent-forwarding,no-X11-forwarding ssh-ed25519 AAAA… sheprd-fleet:FLEET:MEMBER
//! ```
//!
//! `FLEET` and `MEMBER` are the first eight bytes of their ids in hex. The
//! line takes connections from loopback only, which only the tunnel's
//! sessions reach from afar. Rewriting touches only lines tagged with the
//! fleet's own marker, refuses a linked file, reads a bounded one, and
//! replaces it whole.

use crate::{Error, Result, files};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// Only loopback. Port forwarding stays allowed: Sheprd forwards the ports
/// a remote program listens on.
pub const OPTIONS: &str = r#"from="127.0.0.1,::1",no-agent-forwarding,no-X11-forwarding"#;
/// What precedes the fleet and member ids in a fleet member's line.
pub const FLEET_MARKER: &str = "sheprd-fleet:";
/// What precedes a desktop's tag in a loopback-restricted agent desktop line.
/// Distinct from the daemon's `sheprd-desktop:` marker so daemon startup
/// cleanup (`AuthorizedKeys::sweep`) leaves agent-enrolled desktops intact.
pub const DESKTOP_MARKER: &str = "sheprd-agent-desktop:";
/// The largest `authorized_keys` rewritten; a bigger one is not ours to
/// rewrite.
pub const MAX_FILE: u64 = 1024 * 1024;
/// The longest public key accepted.
pub const MAX_KEY: usize = 256;
const ED25519: &str = "ssh-ed25519";

/// `ssh-ed25519 BASE64` from `text`, its comment dropped, when it is one:
/// the blob must hold the key type and a 32-byte key.
#[must_use]
pub fn ed25519(text: &str) -> Option<String> {
    if text.len() > MAX_KEY {
        return None;
    }
    let mut fields = text.split_ascii_whitespace();
    let (Some(ED25519), Some(blob)) = (fields.next(), fields.next()) else {
        return None;
    };
    let bytes = STANDARD.decode(blob).ok()?;
    // string "ssh-ed25519", then string of the 32-byte key.
    let expected = [
        &(ED25519.len() as u32).to_be_bytes()[..],
        ED25519.as_bytes(),
        &32u32.to_be_bytes(),
    ]
    .concat();
    (bytes.len() == expected.len() + 32 && bytes.starts_with(&expected))
        .then(|| format!("{ED25519} {blob}"))
}

/// The line for a fleet member: `tag` is `FLEET:MEMBER`, `key` a key
/// [`ed25519`] accepted.
#[must_use]
pub fn fleet_line(tag: &str, key: &str) -> String {
    format!("{OPTIONS} {key} {FLEET_MARKER}{tag}")
}

/// The `FLEET:MEMBER` tag of a line the fleet wrote; a line the user
/// wrote, even one ending in the marker, has none.
#[must_use]
pub fn fleet_tag(line: &str) -> Option<&str> {
    if !line.starts_with(OPTIONS) {
        return None;
    }
    line.split_ascii_whitespace()
        .last()?
        .strip_prefix(FLEET_MARKER)
}

/// `~/.ssh/authorized_keys` of the user the agent runs as. Windows keeps
/// administrators' keys elsewhere, and its OpenSSH server is rarely on.
pub fn of_user() -> Result<PathBuf> {
    if cfg!(windows) {
        return Err(Error::Unsupported);
    }
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|home| home.is_absolute())
        .ok_or(Error::NoHome)?;
    Ok(home.join(".ssh").join("authorized_keys"))
}

/// Makes the lines of fleet `fleet` (its short id) in `path` exactly
/// `members`, each `(MEMBER, KEY)`. Lines the user wrote, and other
/// fleets' lines, stay as they are, byte for byte, whatever their
/// encoding. A missing file with nothing to add stays missing; an
/// unchanged one is not written. Blocking.
pub fn set_fleet(path: &Path, fleet: &str, members: &[(String, String)]) -> Result<()> {
    let prefix = format!("{fleet}:");
    let added: Vec<Vec<u8>> = members
        .iter()
        .map(|(member, key)| fleet_line(&format!("{fleet}:{member}"), key).into_bytes())
        .collect();
    rewrite(path, |tag| tag.starts_with(&prefix), &added)
}

/// The line for a desktop authorized over a relay: `tag` identifies the
/// desktop, `key` is a key [`ed25519`] accepted.
#[must_use]
pub fn desktop_line(tag: &str, key: &str) -> String {
    format!("{OPTIONS} {key} {DESKTOP_MARKER}{tag}")
}

/// The tag of a loopback-restricted desktop line; a line the user wrote has none.
#[must_use]
pub fn desktop_tag(line: &str) -> Option<&str> {
    if !line.starts_with(OPTIONS) {
        return None;
    }
    line.split_ascii_whitespace()
        .last()?
        .strip_prefix(DESKTOP_MARKER)
}

/// Writes a loopback-restricted line for desktop `tag` with `key` (replacing
/// any earlier line for `tag`), leaving user lines and fleet lines untouched.
/// Refuses a symlink and writes atomically. Blocking.
pub fn allow_desktop(path: &Path, tag: &str, key: &str) -> Result<()> {
    let added = vec![desktop_line(tag, key).into_bytes()];
    rewrite_matching(path, |line| desktop_tag(line) == Some(tag), &added)
}

/// Removes every fleet's lines from `path`: for an agent that must shut
/// its fleet out and can no longer tell which fleet that is. Blocking.
pub fn clear_fleets(path: &Path) -> Result<()> {
    rewrite(path, |_| true, &[])
}

/// Rewrites `path` without the fleet lines whose tag is `ours`, then with
/// `added`. Lines the user wrote stay byte for byte.
fn rewrite(path: &Path, ours: impl Fn(&str) -> bool, added: &[Vec<u8>]) -> Result<()> {
    rewrite_matching(path, |line| fleet_tag(line).is_some_and(&ours), added)
}

/// An exclusive cross-process lock for an `authorized_keys` file, shared by
/// `sheprd-relay-agent` and `sheprd-remote-control` so concurrent enrollments,
/// revocations, and fleet updates never overwrite one another or resurrect a
/// removed key.
#[derive(Debug)]
pub struct Lock {
    _file: fs::File,
}

/// Waits for an exclusive lock on the sibling lock file next to `path`,
/// creating `path`'s parent directory with mode `0700` when missing and
/// refusing a symlinked lock file. Blocking.
pub fn lock(path: &Path) -> Result<Lock> {
    let parent = files::parent_dir(path);
    let name = path
        .file_name()
        .filter(|name| !name.is_empty())
        .map_or_else(
            || "authorized_keys".to_owned(),
            |name| name.to_string_lossy().into_owned(),
        );
    let lock_path = parent.join(format!(".{name}.sheprd.lock"));
    if let Ok(meta) = fs::symlink_metadata(&lock_path)
        && meta.file_type().is_symlink()
    {
        return Err(Error::Linked { path: lock_path });
    }
    files::create_private_dir(parent)?;
    let mut options = fs::OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    let file = options.open(&lock_path).map_err(|source| Error::Io {
        path: lock_path.clone(),
        source,
    })?;
    if fs::symlink_metadata(&lock_path).is_ok_and(|meta| meta.file_type().is_symlink()) {
        return Err(Error::Linked { path: lock_path });
    }
    file.lock().map_err(|source| Error::Io {
        path: lock_path,
        source,
    })?;
    Ok(Lock { _file: file })
}

/// Rewrites `path` without the UTF-8 lines matching `remove`, then with
/// `added`. Lines the user wrote stay byte for byte. Serialized across
/// processes by [`lock`].
fn rewrite_matching(path: &Path, remove: impl Fn(&str) -> bool, added: &[Vec<u8>]) -> Result<()> {
    let ours = |line: &[u8]| {
        std::str::from_utf8(line).is_ok_and(|line| remove(line.trim_end_matches('\r')))
    };
    if added.is_empty() && !files::parent_dir(path).exists() {
        return Ok(());
    }
    let _lock = lock(path)?;
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            return Err(Error::Linked {
                path: path.to_owned(),
            });
        }
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            if added.is_empty() {
                return Ok(());
            }
        }
        Err(source) => {
            return Err(Error::Io {
                path: path.to_owned(),
                source,
            });
        }
    }
    let bytes = files::read_bounded(path, MAX_FILE)?.unwrap_or_default();
    let mut before: Vec<&[u8]> = bytes.split(|byte| *byte == b'\n').collect();
    // The newline that ends the last line starts no line of its own.
    if before.last().is_some_and(|last| last.is_empty()) {
        before.pop();
    }
    let mut lines: Vec<&[u8]> = before.iter().copied().filter(|line| !ours(line)).collect();
    lines.extend(added.iter().map(Vec::as_slice));
    if lines == before {
        return Ok(());
    }
    let mut content = lines.join(&b'\n');
    content.push(b'\n');
    files::write_private(path, &content)
}

#[cfg(test)]
pub(crate) mod tests;
