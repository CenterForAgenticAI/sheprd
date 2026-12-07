//! Clicks the app may trust on notifications it did not post itself. On
//! Windows and Linux a click on one of the daemon's notifications reaches
//! the app as a `sheprd://notification` link, which any web page or local
//! program can also open. So the daemon signs the tags it posts there with
//! a key only this user's files hold, and the app opens an agent from a
//! link only when its tag carries that signature. macOS hands the app the
//! click itself, never through a link, so tags stay plain there.

use crate::text;
use sha2::{Digest, Sha256};
use sheprd_backend::TerminalId;
use std::{
    io,
    path::{Path, PathBuf},
};

/// What separates a tag from its signature.
const SEPARATOR: char = '~';
/// Hex characters of the signature kept: 128 bits.
const SIGNATURE_LEN: usize = 32;

/// The key's file in the app's state directory.
pub fn key_path(state: &Path) -> PathBuf {
    state.join("notify").join("click.key")
}

/// The key at `path`, made the first time: 32 random bytes, as hex,
/// readable by this user alone.
pub fn load_or_create(path: &Path) -> io::Result<String> {
    if let Some(key) = read(path) {
        return Ok(key);
    }
    let mut bytes = [0_u8; 32];
    getrandom::fill(&mut bytes).map_err(io::Error::other)?;
    let key = hex(&bytes);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    match options.open(path) {
        Ok(mut file) => {
            io::Write::write_all(&mut file, key.as_bytes())?;
            Ok(key)
        }
        // Another process made it first: use theirs.
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            read(path).ok_or_else(|| io::Error::other("the click key is unreadable"))
        }
        Err(error) => Err(error),
    }
}

/// The key at `path`, when there is a well-formed one.
pub fn read(path: &Path) -> Option<String> {
    let key = std::fs::read_to_string(path).ok()?;
    let key = key.trim();
    (key.len() == 64 && key.bytes().all(|byte| byte.is_ascii_hexdigit())).then(|| key.to_owned())
}

/// The tag of `terminal`'s notification, signed with `key`.
pub fn signed_tag(key: &str, terminal: &TerminalId) -> String {
    format!(
        "{}{SEPARATOR}{}",
        text::tag(terminal),
        signature(key, terminal)
    )
}

/// The terminal a signed tag names, when `key` signed it.
pub fn verify(key: &str, tag: &str) -> Option<TerminalId> {
    let (tag, signature_given) = tag.rsplit_once(SEPARATOR)?;
    let terminal = text::terminal_of(tag)?;
    let expected = signature(key, &terminal);
    // Equal length, compared in full, so timing says nothing of the key.
    let same = expected.len() == signature_given.len()
        && expected
            .bytes()
            .zip(signature_given.bytes())
            .fold(0_u8, |diff, (a, b)| diff | (a ^ b))
            == 0;
    same.then_some(terminal)
}

fn signature(key: &str, terminal: &TerminalId) -> String {
    let digest = Sha256::new()
        .chain_update(b"sheprd-notify click\0")
        .chain_update(key.as_bytes())
        .chain_update(b"\0")
        .chain_update(terminal.as_str().as_bytes())
        .finalize();
    let mut hex = hex(&digest);
    hex.truncate(SIGNATURE_LEN);
    hex
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn only_a_tag_this_key_signed_opens_its_agent() {
        let dir = tempfile::tempdir().unwrap();
        let path = key_path(dir.path());
        let key = load_or_create(&path).unwrap();
        assert_eq!(load_or_create(&path).unwrap(), key, "made once");
        let terminal = TerminalId::new("t7").unwrap();
        let tag = signed_tag(&key, &terminal);
        assert!(tag.starts_with("herdr-core:t7~"));
        assert_eq!(verify(&key, &tag), Some(terminal.clone()));
        // A guessed or altered tag is refused.
        assert_eq!(verify(&key, "herdr-core:t7"), None);
        assert_eq!(verify(&key, "herdr-core:t7~0000"), None);
        let other = signed_tag(&key, &TerminalId::new("t8").unwrap());
        let swapped = format!("herdr-core:t7~{}", other.rsplit_once('~').unwrap().1);
        assert_eq!(verify(&key, &swapped), None);
        let stranger = "0".repeat(64);
        assert_eq!(verify(&stranger, &tag), None);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o077, 0, "only this user reads the key");
        }
    }
}
