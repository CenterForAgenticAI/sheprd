//! Checks for untrusted text shown in the app.

use crate::protocol::{ClientShellSnapshot, ClientShellTab};

pub use sheprd_chat_protocol::naming::{caption, unsafe_char};

/// A tab's display label, with a useful fallback for an agent transport marker.
/// This does not mutate the authoritative snapshot or a user's labels.
pub fn tab_label<'a>(snapshot: &'a ClientShellSnapshot, tab: &'a ClientShellTab) -> &'a str {
    caption(&tab.label)
        .or_else(|| {
            snapshot
                .panes
                .iter()
                .filter(|pane| pane.tab_id == tab.tab_id)
                .find_map(|pane| pane.label.as_deref().and_then(caption))
        })
        .or_else(|| {
            snapshot
                .agents
                .iter()
                .filter(|agent| agent.tab_id == tab.tab_id)
                .find_map(|agent| agent.title.as_deref().and_then(caption))
        })
        .or_else(|| {
            snapshot
                .workspaces
                .iter()
                .find(|workspace| workspace.workspace_id == tab.workspace_id)
                .and_then(|workspace| caption(&workspace.label))
        })
        .unwrap_or("Terminal")
}

/// `text` cut to `limit` characters, without the characters `unsafe_char`
/// refuses.
pub fn safe_text(text: &str, limit: usize) -> String {
    // Bound scanning as well as output, even for a payload made entirely of controls.
    text.chars()
        .take(limit)
        .filter(|c| !unsafe_char(*c))
        .collect()
}

#[cfg(test)]
mod tests;
