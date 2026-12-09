//! Markdown image lines (`![alt](target "title")`) in a message: a web address
//! to fetch on request (with its caption), or a local file `sheprd-acp` shows
//! after the message.

use super::Part;
use crate::chat::visual::VisualId;
use sheprd_chat_protocol::MAX_CAPTION;

/// A line that is only a Markdown picture, `![alt](target)` or
/// `![alt](target "title")`: a web address to fetch on request, or a file
/// `sheprd-acp` shows after the message.
pub(super) fn parse(line: &str) -> Option<Part> {
    let trimmed = line.trim();
    let rest = trimmed.strip_prefix("![")?;
    let (alt, rest) = rest.split_once("](")?;
    if alt.contains(['[', ']']) {
        return None;
    }
    let end = link_end(rest)?;
    // Nothing may follow the closing `)` on a standalone picture line.
    if end + 1 != rest.len() {
        return None;
    }
    let inner = rest[..end].trim();
    let (target, title) = inner
        .strip_prefix('<')
        .and_then(|after| after.split_once('>'))
        .unwrap_or_else(|| inner.split_once(char::is_whitespace).unwrap_or((inner, "")));
    let target = target.trim();
    if target.is_empty() || target.starts_with("data:") {
        return None;
    }
    let caption = caption(alt, title);
    let alt = crate::notifications::safe_text(&unescaped(alt.trim()), 200);
    if target.starts_with("http://") || target.starts_with("https://") {
        let url = crate::browser::WebUrl::try_from(target).ok()?;
        return Some(Part::Remote {
            id: VisualId::of(url.as_str()),
            url,
            alt,
            caption,
        });
    }
    // sheprd-acp reads a path or a file URL; any other scheme stays text. A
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

/// Where the `)` closing a link's target and title is in `rest`: not one
/// inside `<…>`, a quoted title, or balanced parentheses, nor one escaped
/// with a backslash.
fn link_end(rest: &str) -> Option<usize> {
    let mut quote = None;
    let mut angle = false;
    let mut depth = 0usize;
    let mut after_space = false;
    let mut escaped = false;
    for (index, ch) in rest.char_indices() {
        if std::mem::take(&mut escaped) {
            after_space = false;
            continue;
        }
        match (quote, ch) {
            (_, '\\') => escaped = true,
            (Some(open), _) if ch == open => quote = None,
            (Some(_), _) => {}
            _ if angle => angle = ch != '>',
            (None, '<') if index == rest.len() - rest.trim_start().len() => angle = true,
            (None, '"' | '\'') if after_space => quote = Some(ch),
            (None, '(') => depth += 1,
            (None, ')') if depth == 0 => return Some(index),
            (None, ')') => depth -= 1,
            _ => {}
        }
        after_space = ch.is_whitespace();
    }
    None
}

/// `text` with Markdown's backslash escapes of punctuation undone.
fn unescaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        let escaped = (ch == '\\').then(|| chars.next_if(char::is_ascii_punctuation));
        out.push(escaped.flatten().unwrap_or(ch));
    }
    out
}

/// A picture's caption from its alt text and its quoted title, each on one
/// line, bounded to [`MAX_CAPTION`] characters.
fn caption(alt: &str, title: &str) -> Option<String> {
    let title = title.trim();
    let title = ['"', '\'']
        .iter()
        .find_map(|quote| title.strip_prefix(*quote)?.strip_suffix(*quote))
        .or_else(|| title.strip_prefix('(')?.strip_suffix(')'))
        .unwrap_or("");
    let line = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    let caption = [line(&unescaped(alt)), line(&unescaped(title))]
        .into_iter()
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    (!caption.is_empty()).then(|| caption.chars().take(MAX_CAPTION).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_remote_and_local_pictures_with_captions_and_titles() {
        let remote = parse(
            r#"![Variant A · glass pill](https://example.com/a.png "Matches the viewer's buttons")"#, // i18n: data
        );
        match remote {
            Some(Part::Remote {
                url, alt, caption, ..
            }) => {
                assert_eq!(url.as_str(), "https://example.com/a.png");
                assert_eq!(alt, "Variant A · glass pill");
                assert_eq!(
                    caption.as_deref(),
                    Some("Variant A · glass pill\nMatches the viewer's buttons")
                );
            }
            other => panic!("expected Part::Remote, got {other:?}"),
        }

        let local = parse(r#"![Chart](<docs/my shot (1).png> "Revenue (USD)")"#); // i18n: data
        match local {
            Some(Part::Picture { alt }) => assert_eq!(alt, "Chart"),
            other => panic!("expected Part::Picture, got {other:?}"),
        }

        // Trailing prose keeps it as normal inline text.
        assert!(parse("![a](https://example.com/a.png) and more").is_none());
    }
}
