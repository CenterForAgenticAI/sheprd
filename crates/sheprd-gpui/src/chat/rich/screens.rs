//! Navigation buttons in agent replies. Keep the address on the link and
//! the words on the text run, so selection and hit testing agree.

use crate::{
    NavigationTarget,
    chat::{
        rich::{Inline, Style},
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
    if token.len() > crate::release_notes::MAX_URL || token.contains(char::is_whitespace) {
        return None;
    }
    let url = if token.starts_with("sheprd://") {
        token.to_owned()
    } else {
        address(token)?
    };
    let link = screen_link::parse(&url)?;
    Some(Inline::Text(
        label(&link),
        Style {
            link: Some(url),
            screen: true,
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

/// Preserve an agent's descriptive name, even when it carries emphasis.
pub(in crate::chat) fn replacement(text: &str, url: &str) -> Option<String> {
    let link = screen_link::parse(url)?;
    let text = text.trim();
    let is_id = match &link {
        Link::Screen {
            target:
                NavigationTarget::Pane(id) | NavigationTarget::Workspace(id) | NavigationTarget::Tab(id),
            ..
        } => text == id,
        Link::Thread { .. } => address(text).is_some(),
    };
    (is_id || text == url || text.is_empty()).then(|| label(&link))
}
