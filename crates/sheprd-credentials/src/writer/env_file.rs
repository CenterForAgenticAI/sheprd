//! `KEY=value` lines in a dotenv file: upserted or removed, the file
//! replaced whole each time.

use super::{Error, confined::Place};
use zeroize::Zeroizing;

/// Sets `key` to `value` in the env file at `place`, replacing its line or
/// adding one at the end.
pub(super) fn upsert(place: &Place, key: &str, value: &str) -> Result<(), Error> {
    let existing = place.read()?;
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
    place.replace(out.as_bytes())
}

/// Removes `key`'s lines from the env file at `place`: false when it had
/// none. A file left with nothing in it is deleted.
pub(super) fn remove(place: &Place, key: &str) -> Result<bool, Error> {
    let existing = place.read()?;
    let prefix = format!("{key}=");
    let kept: Vec<&str> = existing
        .lines()
        .filter(|line| !line.starts_with(&prefix))
        .collect();
    if kept.len() == existing.lines().count() {
        return Ok(false);
    }
    if kept.iter().all(|line| line.trim().is_empty()) {
        return place.remove();
    }
    let mut out = Zeroizing::new(kept.join("\n"));
    out.push('\n');
    place.replace(out.as_bytes())?;
    Ok(true)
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
