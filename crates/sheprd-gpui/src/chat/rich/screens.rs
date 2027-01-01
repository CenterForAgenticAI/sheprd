//! Navigation buttons in agent replies. Keep the address on the link and
//! the words on the text run, so selection and hit testing agree.

use crate::{
    NavigationTarget,
    chat::{
        rich::{Inline, ScreenLabel, Style},
        screen_link::{self, Link},
    },
    i18n::fl,
};

/// Only infer addresses for whole tokens in the formats the daemons issue.
/// In particular, a bare `t7` or `space-name` is ordinary prose.
fn address(token: &str) -> Option<String> {
    if let Some(id) = token.strip_prefix("core:t")
        && !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        && crate::chat::core_pane::terminal_of(token).is_some()
    {
        return Some(format!("sheprd://term/{token}"));
    }
    if let Some(id) = token.strip_prefix("space-")
        && id.len() == 16
        && id.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Some(format!("sheprd://workspace/{token}"));
    }
    None
}

pub(super) fn bare(token: &str, style: &Style) -> Option<Inline> {
    if token.len() > crate::release_notes::MAX_URL
        || token.contains(|ch: char| ch.is_whitespace() || crate::notifications::unsafe_char(ch))
    {
        return None;
    }
    let (url, source) = if token.starts_with("sheprd://") {
        (token.to_owned(), ScreenLabel::Url)
    } else {
        (address(token)?, ScreenLabel::Id)
    };
    let link = screen_link::parse(&url)?;
    Some(Inline::Text(
        label(&link),
        Style {
            link: Some(url),
            screen: Some(source),
            ..style.clone()
        },
    ))
}

fn label(link: &Link) -> String {
    match link {
        Link::Screen {
            target: NavigationTarget::Workspace(_),
            ..
        } => fl!("open-checkout-operation"),
        Link::Screen { .. } => fl!("chat-vm-open-tab"),
        Link::Thread { .. } => fl!("chat-board-open"),
    }
}

fn screen_id(link: Link) -> Option<String> {
    match link {
        Link::Screen {
            target:
                NavigationTarget::Pane(id) | NavigationTarget::Workspace(id) | NavigationTarget::Tab(id),
            ..
        } => Some(id),
        Link::Thread { .. } => None,
    }
}

impl ScreenLabel {
    pub(super) fn inert_text(self, text: &str, url: &str) -> String {
        let mut shown = match self {
            Self::Named => text.to_owned(),
            Self::Url => url.to_owned(),
            Self::Id => screen_link::parse(url)
                .and_then(screen_id)
                .unwrap_or_else(|| url.to_owned()),
        };
        // Decoding a path segment can introduce controls absent from the URL.
        shown.retain(|ch| !crate::notifications::unsafe_char(ch));
        shown
    }
}

/// Preserve an agent's descriptive name, even when it carries emphasis.
pub(in crate::chat) fn replacement(text: &str, url: &str) -> Option<(String, ScreenLabel)> {
    let link = screen_link::parse(url)?;
    let text = text.trim();
    if text == url || text.is_empty() {
        return Some((label(&link), ScreenLabel::Url));
    }
    let button = label(&link);
    let is_id = match screen_id(link) {
        Some(id) => text == id,
        None => address(text).is_some(),
    };
    is_id.then_some((button, ScreenLabel::Id))
}

#[cfg(test)]
mod tests {
    use crate::chat::rich::ScreenLabel;

    #[test]
    fn screen_buttons_filter_controls_after_decoding_inert_ids() {
        assert_eq!(
            ScreenLabel::Id.inert_text("", "sheprd://term/a%E2%80%AEb%00"),
            "ab"
        );
        assert_eq!(
            ScreenLabel::Url.inert_text("", "sheprd://chat/a\u{202e}b"),
            "sheprd://chat/ab"
        );
        assert_eq!(
            ScreenLabel::Named.inert_text("Re\u{2066}view", "sheprd://chat/core:t7"),
            "Review"
        );
    }
}
