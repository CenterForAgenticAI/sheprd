//! `KEY=value` lines in a dotenv file: upserted or removed, the file
//! replaced whole each time.

use super::{
    Error,
    confined::{refuse_non_file, remove_regular, replace_private},
};
use std::{fs, io::ErrorKind, path::Path};
use zeroize::Zeroizing;

/// Sets `key` to `value` in the env file at `path`, replacing its line or
/// adding one at the end.
pub(super) fn upsert(path: &Path, key: &str, value: &str) -> Result<(), Error> {
    let existing = read(path)?;
    let prefix = format!("{key}=");
    let replacement = Zeroizing::new(format!("{prefix}{}", *format_env_value(value)));
    let mut lines: Vec<&str> = existing.lines().collect();
    if let Some(slot) = lines.iter_mut().find(|line| line.starts_with(&prefix)) {
        *slot = replacement.as_str();
    } else {
        lines.push(replacement.as_str());
    }
    let mut out = Zeroizing::new(lines.join("\n"));
    out.push('\n');
    replace_private(path, out.as_bytes())
}

/// Removes `key`'s lines from the env file at `path`: false when it had
/// none. A file left with nothing in it is deleted.
pub(super) fn remove(path: &Path, key: &str) -> Result<bool, Error> {
    let existing = read(path)?;
    let prefix = format!("{key}=");
    let kept: Vec<&str> = existing
        .lines()
        .filter(|line| !line.starts_with(&prefix))
        .collect();
    if kept.len() == existing.lines().count() {
        return Ok(false);
    }
    if kept.iter().all(|line| line.trim().is_empty()) {
        return remove_regular(path);
    }
    let mut out = Zeroizing::new(kept.join("\n"));
    out.push('\n');
    replace_private(path, out.as_bytes())?;
    Ok(true)
}

/// The file's text, or nothing when it does not exist yet.
fn read(path: &Path) -> Result<Zeroizing<String>, Error> {
    refuse_non_file(path)?;
    match fs::read_to_string(path) {
        Ok(content) => Ok(Zeroizing::new(content)),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(Zeroizing::default()),
        Err(source) => Err(Error::Write {
            path: path.to_path_buf(),
            source,
        }),
    }
}

/// `value` as dotenv reads it: bare when it can be, else double-quoted with
/// backslash escapes.
pub(super) fn format_env_value(value: &str) -> Zeroizing<String> {
    let needs_quotes = value.is_empty()
        || value
            .chars()
            .any(|c| c.is_whitespace() || matches!(c, '#' | '"' | '\'' | '\\' | '$' | '`'));
    if !needs_quotes {
        return Zeroizing::new(value.to_owned());
    }
    let escaped = value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
        .replace('\r', "\\r");
    Zeroizing::new(format!("\"{escaped}\""))
}
