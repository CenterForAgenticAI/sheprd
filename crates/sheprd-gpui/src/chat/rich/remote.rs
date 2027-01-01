//! Links that do not open where they are read. File links in a conversation
//! from another host, first. Their paths name files
//! there, so they are shown as inert text with the path written out after
//! the label; the drawn text and the selectable text both come from here,
//! so a copy matches what is on screen byte for byte.

use crate::chat::rich::{Inline, Style};
use crate::{browser::WebUrl, terminal::file_target};
use std::borrow::Cow;

/// `content` with each file link made inert and its target appended once.
pub(in crate::chat) fn remote_content(content: &[Inline]) -> Cow<'_, [Inline]> {
    inert_content(content, |url| {
        file_target(url).is_some()
            || matches!(
                crate::chat::screen_link::parse(url),
                Some(crate::chat::screen_link::Link::Screen { host: None, .. })
            )
    })
}

/// `content` from someone else, such as a pull request's author: each link
/// but a web page's is made inert, its target appended once.
pub(in crate::chat) fn web_content(content: &[Inline]) -> Cow<'_, [Inline]> {
    inert_content(content, |url| WebUrl::try_from(url).is_err())
}

fn inert_content(content: &[Inline], inert: impl Fn(&str) -> bool) -> Cow<'_, [Inline]> {
    if !content.iter().any(|part| {
        matches!(part, Inline::Text(_, style)
            if style.link.as_deref().is_some_and(&inert))
    }) {
        return Cow::Borrowed(content);
    }
    let mut shown = Vec::new();
    for (index, part) in content.iter().enumerate() {
        let Inline::Text(text, style) = part else {
            shown.push(part.clone());
            continue;
        };
        let Some(target) = style.link.as_deref().filter(|url| inert(url)) else {
            shown.push(part.clone());
            continue;
        };
        let mut plain = style.clone();
        plain.link = None;
        if let Some(label) = plain.screen.take() {
            shown.push(Inline::Text(label.inert_text(text, target), plain));
            continue;
        }
        shown.push(Inline::Text(text.clone(), plain));
        // Emphasis/code can split one label into several styled text spans.
        // Keep their formatting, then show its destination once at the end.
        if !matches!(content.get(index + 1), Some(Inline::Text(_, next))
            if next.link.as_deref() == Some(target))
        {
            let mut suffix = format!(" ({target})");
            suffix.retain(|ch| !crate::notifications::unsafe_char(ch));
            shown.push(Inline::Text(suffix, Style::default()));
        }
    }
    Cow::Owned(shown)
}
