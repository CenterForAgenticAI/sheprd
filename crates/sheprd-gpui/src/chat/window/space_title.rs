//! Names a kept worktree space from its first chat prompt while the space
//! still holds a generated placeholder name (`worktree-green-meadow-54ab`).
//! Main checkouts and user-named spaces are never touched.

use crate::{
    SheprdWindow,
    browser::{Location, Scope, Store},
    chat::core_pane,
    core_terminals::Host,
};
use gpui::Context;
use sheprd_chat_protocol::{EntryKind, Transcript, assist, naming};

impl SheprdWindow {
    /// Renames any kept workspace that still holds a generated worktree
    /// placeholder name as soon as one of its driving chats receives a prompt.
    pub(super) fn name_generated_core_spaces(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(store) = cx.try_global::<Store>() else {
            return false;
        };
        let has_generated = store
            .all_kept_workspaces()
            .iter()
            .any(|ws| !ws.custom && naming::generated_workspace(&ws.label));
        if !has_generated {
            return false;
        }

        let mut renames: Vec<(Scope, String, String)> = Vec::new();
        for tab in store.tabs() {
            let Some(Location::CoreTerminal {
                panes,
                observe: false,
                ..
            }) = &tab.location
            else {
                continue;
            };
            let Some(ws) = store.kept_workspace(&tab.scope, &tab.workspace_id) else {
                continue;
            };
            if ws.custom || !naming::generated_workspace(&ws.label) {
                continue;
            }
            if renames
                .iter()
                .any(|(scope, id, _)| scope == &tab.scope && id == &tab.workspace_id)
            {
                continue;
            }
            let host = Host::of(&tab.scope);
            let title = panes.terminals().into_iter().find_map(|terminal| {
                let key = core_pane::key_on(&host, terminal);
                if let Some(prompt) = self
                    .chats
                    .pane(&key)
                    .and_then(|pane| first_prompt_label(pane.session.transcript()))
                {
                    return Some(prompt);
                }
                // Fallback for tmux chats before/without native chat attachment:
                // `sheprd-acp` only populates `AgentReport.title` once a prompt is sent.
                if terminal.is_tmux()
                    && let Some(info) = self.core_terminals.reported(&host, terminal)
                    && sheprd_core_client::convert::chat_endpoint(info).is_some()
                    && let Some(title) = info.title.as_deref()
                {
                    return naming::prompt_label(title);
                }
                None
            });
            if let Some(title) = title {
                renames.push((tab.scope.clone(), tab.workspace_id.clone(), title));
            }
        }

        if renames.is_empty() {
            return false;
        }
        let mut changed = false;
        for (scope, id, title) in renames {
            if Store::update(cx, |store| store.rename_kept(&scope, &id, &title)) {
                changed = true;
            }
        }
        if changed {
            self.refresh_core_session(cx);
        }
        changed
    }
}

/// The first user prompt in `transcript` that says something, formatted as a
/// space label (at most [`naming::MAX_CHARS`] characters, no agent prefix).
fn first_prompt_label(transcript: &Transcript) -> Option<String> {
    transcript
        .entries
        .iter()
        .find_map(|entry| match &entry.kind {
            EntryKind::User { text, files, .. } => {
                let body = assist::typed(text, *files);
                let source = if body.trim().is_empty() {
                    text.as_str()
                } else {
                    body
                };
                naming::prompt_label(source)
            }
            _ => None,
        })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
