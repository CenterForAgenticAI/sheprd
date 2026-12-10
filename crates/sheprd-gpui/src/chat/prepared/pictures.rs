//! Lines of a message that are only a Markdown picture.

use super::{Part, VisualId};

/// A line that is only a Markdown picture, `![alt](target)`: a web address
/// to fetch on request, or a file herdr-acp shows after the message.
pub(super) fn line(line: &str) -> Option<Part> {
    let inner = line.trim().strip_prefix("![")?.strip_suffix(')')?;
    let (alt, target) = inner.split_once("](")?;
    if alt.contains(['[', ']']) || target.contains(['(', ')']) {
        return None;
    }
    let target = target.trim();
    let target = target
        .strip_prefix('<')
        .and_then(|inner| inner.strip_suffix('>'))
        .unwrap_or_else(|| target.split_whitespace().next().unwrap_or(""));
    let alt = crate::notifications::safe_text(alt.trim(), 200);
    if target.is_empty() || target.starts_with("data:") {
        return None;
    }
    if target.starts_with("http://") || target.starts_with("https://") {
        let url = crate::browser::WebUrl::try_from(target).ok()?;
        return Some(Part::Remote {
            id: VisualId::of(url.as_str()),
            url,
            alt,
        });
    }
    // herdr-acp reads a path or a file URL; any other scheme stays text. A
    // Windows drive letter looks like a one-letter scheme.
    let scheme = target.split_once(':').map(|(scheme, _)| scheme);
    if scheme.is_some_and(|scheme| {
        scheme.len() > 1
            && scheme != "file"
            && scheme
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || "+-.".contains(ch))
    }) {
        return None;
    }
    Some(Part::Picture { alt })
}
