//! Bridge between `SheprdWindow` and `InteractionStore`: ingests newly arrived
//! chat interactions, re-evaluates Smart Escalation presence, focuses source
//! chat panes, sends user replies from modal choices/runbooks/diffs, and
//! locates the originating workspace root for the secret-safe vault.

use super::{
    ActiveInteraction, ChatEntrySync, InteractionStore, ParsedInteraction, Presence,
    sync_hud_deferred,
};
use crate::{
    NavigationTarget, SheprdWindow,
    chat::{
        core_pane,
        prepared::{Body, Part},
    },
    i18n::fl,
    window::Flash,
};
use gpui::{App, Context, Window};
use sheprd_chat_protocol::{Command, EntryId};
use sheprd_control_protocol::protocol::modal::CueKind;
use std::{path::PathBuf, time::Instant};

impl SheprdWindow {
    /// Syncs newly arrived interaction directives & cues from every live chat
    /// pane in this window into [`InteractionStore`] and refreshes presence
    /// escalation for active modals.
    pub(crate) fn sync_chat_interactions(&mut self, window: &Window, cx: &mut Context<Self>) {
        let now = Instant::now();
        let win_id = window.window_handle().window_id();
        let volume = self.sound.cue_volume();
        let window_modals = self.config.chat.agent_modals;
        let global_modals = self.config.chat.global_modals;
        let progress_pill = self.config.chat.progress_pill;

        let focused_pane = self
            .live
            .snapshot
            .as_deref()
            .and_then(|s| s.focused_pane_id.clone());
        let active_window = self.active;
        // A herdr-core pane is in no Herdr snapshot: its chat is being read
        // while its tab shows it. Herdr's focused pane is behind the
        // workspace the app keeps when one is in front.
        let on_screen = self.on_screen_chat_panes(cx);
        let herdr_in_front = self.kept_in_front().is_none();
        let in_view = |pane_id: &str| {
            if core_pane::parse_key(pane_id).is_some() {
                self.chats.shown(pane_id) && on_screen.iter().any(|pane| pane == pane_id)
            } else {
                herdr_in_front && focused_pane.as_deref() == Some(pane_id)
            }
        };

        let Some(store) = (if self.chats.panes().next().is_none() {
            InteractionStore::try_global(cx)
        } else {
            Some(InteractionStore::global(cx))
        }) else {
            return;
        };

        let mut any_changed = false;
        store.update(cx, |s, cx| {
            for pane in self.chats.panes() {
                let Some(keys) = pane.interaction_keys() else {
                    continue;
                };
                let pane_id = pane.target.pane_id.as_str();
                let endpoint_id = self.chat_endpoint_id(pane_id);
                // Looked up only for a chat that has a card to name.
                let mut workspace = None;
                s.begin_pane_sync(pane_id, pane.session.snapshots());
                let presence = Presence::of(active_window, in_view(pane_id));
                for &(entry_id, revision) in keys {
                    let Some(body) = pane.prepared.body(entry_id) else {
                        continue;
                    };
                    let (interactions, cues) = extract_interactions(&body);
                    if workspace.is_none() && !interactions.is_empty() {
                        workspace = Some(self.workspace_info_for_pane(pane_id, cx));
                    }
                    let (workspace_label, workspace_root) = workspace
                        .as_ref()
                        .map_or(("", None), |(label, root)| (label.as_str(), root.clone()));
                    any_changed |= s.sync_chat_entry(ChatEntrySync {
                        window_id: win_id,
                        endpoint_id,
                        pane_id,
                        agent_label: &pane.session.transcript().agent,
                        workspace_label,
                        workspace_root,
                        entry_id,
                        revision,
                        origin: pane.session.interaction_origin(entry_id),
                        presence,
                        interactions: &interactions,
                        cues: &cues,
                        now,
                        volume,
                        window_modals_enabled: window_modals,
                        global_modals_enabled: global_modals,
                        progress_pill_enabled: progress_pill,
                    });
                }
            }
            any_changed |= s.refresh_presence(win_id, active_window, in_view, global_modals, now);
            let needs_hud = !s.hud_open && !s.global_hud_items(now).is_empty();
            if any_changed || needs_hud {
                sync_hud_deferred(cx);
            }
            if any_changed {
                cx.notify();
            }
        });
        if any_changed {
            cx.notify();
        }
    }

    /// Goes to the message that asked for `item`: its host, workspace, tab
    /// and pane, scrolled to it, with the card back in the message rather
    /// than over it. Says so when that chat is gone.
    pub(crate) fn go_to_interaction(
        &mut self,
        item: &ActiveInteraction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(pane_id) = item.source.pane_id.as_deref() else {
            return;
        };
        if !self.focus_chat_pane(item.source.endpoint_id.as_deref(), pane_id, window, cx) {
            self.show_flash(Flash::warning(fl!("library-chat-closed")), cx);
            return;
        }
        // Turned to its terminal, the pane would hide the message.
        if self.chats.raw(pane_id) {
            self.set_chat_raw(pane_id, false, window, cx);
        }
        // A chat still attaching has no message to go to yet: its card stays.
        if let Some(entry) = item.entry_id
            && self.chats.pane(pane_id).is_some()
        {
            let reached = self.go_to_chat_entry(pane_id, entry, cx);
            let global_modals = self.config.chat.global_modals;
            InteractionStore::global(cx).update(cx, |store, cx| {
                // Without its message to hold it, the card is all there is.
                let moved = if reached {
                    store.return_to_chat(&item.id)
                } else {
                    store.open_card(&item.id, global_modals)
                };
                if moved {
                    cx.notify();
                }
            });
        }
        cx.notify();
    }

    /// Scrolls the chat keyed `pane_id` to `entry`, paging back to it when it
    /// is not loaded. False when it can no longer be.
    fn go_to_chat_entry(&mut self, pane_id: &str, entry: EntryId, cx: &mut Context<Self>) -> bool {
        let Some(chat) = self.chats.pane_mut(pane_id) else {
            return false;
        };
        let transcript = chat.session.transcript();
        if transcript
            .entries
            .last()
            .is_some_and(|last| last.id == entry)
        {
            // The end shows the newest message and keeps following it.
            self.jump_chat_to_end(pane_id, cx);
        } else if transcript.entry(entry).is_some() {
            self.go_to_chat_turn(pane_id, entry.0, cx);
        } else if chat.seek_older(entry) {
            self.redraw_terminal(cx);
        } else {
            return false;
        }
        true
    }

    /// Shows the chat keyed `pane_id` with the keyboard in it, on the host
    /// `endpoint_id`, else the selected one. A herdr-core key names its own
    /// host. False when no tab or host holds it.
    pub(crate) fn focus_chat_pane(
        &mut self,
        endpoint_id: Option<&str>,
        pane_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if let Some((host, terminal)) = core_pane::parse_key(pane_id) {
            return self
                .core_endpoint_index(&host)
                .is_some_and(|index| self.show_core_terminal_on(index, &terminal, window, cx));
        }
        let endpoint_id = endpoint_id
            .unwrap_or(&self.endpoints[self.selected_endpoint].id)
            .to_owned();
        let moved = self.navigate_endpoint(&endpoint_id, NavigationTarget::Pane(pane_id), cx);
        if moved {
            window.focus(&self.focus, cx);
        }
        moved
    }

    /// The host of the attached chat keyed `pane_id`: the one its herdr-core
    /// key names, else the selected one, whose Herdr panes alone are looked
    /// up by id.
    pub(crate) fn chat_endpoint_id(&self, pane_id: &str) -> &str {
        let index = core_pane::parse_key(pane_id)
            .and_then(|(host, _)| self.core_endpoint_index(&host))
            .unwrap_or(self.selected_endpoint);
        &self.endpoints[index].id
    }

    /// Sends a user response (choice click, runbook completion, diff approval,
    /// or redacted vault receipt) back into the originating chat pane.
    pub(crate) fn send_interaction_reply(
        &mut self,
        pane_id: &str,
        text: &str,
        cx: &mut Context<Self>,
    ) {
        if let Some(pane) = self.chats.pane_mut(pane_id) {
            let origin = Some(pane.target.origin(cx));
            let _ = crate::day_journal::send_chat(
                pane,
                Command::Prompt {
                    attachments: Vec::new(),
                    origin,
                    text: text.to_owned(),
                },
            );
            cx.notify();
        }
    }

    /// Label and root directory of the workspace that owns `pane_id`.
    /// A herdr-core pane has its label alone: its folder may be on another
    /// computer, where nothing here can write.
    pub(crate) fn workspace_info_for_pane(
        &self,
        pane_id: &str,
        cx: &App,
    ) -> (String, Option<PathBuf>) {
        if let Some((host, terminal)) = core_pane::parse_key(pane_id) {
            let label = self
                .core_endpoint_index(&host)
                .and_then(|index| self.core_terminal_workspace_label(index, &terminal, cx))
                .map_or_else(|| "workspace".to_owned(), |(_, label)| label);
            return (label, None);
        }
        self.live
            .snapshot
            .as_deref()
            .and_then(|s| {
                let pane = s.panes.iter().find(|p| p.pane_id == pane_id)?;
                let ws = s
                    .workspaces
                    .iter()
                    .find(|w| w.workspace_id == pane.workspace_id)?;
                let root = (!ws.new_workspace_cwd.is_empty())
                    .then(|| PathBuf::from(&ws.new_workspace_cwd));
                Some((ws.label.clone(), root))
            })
            .unwrap_or_else(|| ("workspace".to_owned(), None))
    }

    /// Root directory of the workspace that owns `pane_id`.
    pub(crate) fn workspace_path_for_pane(&self, pane_id: &str, cx: &App) -> Option<PathBuf> {
        self.workspace_info_for_pane(pane_id, cx).1
    }

    /// Root directory of `workspace_id`, when shown in this window.
    pub(crate) fn workspace_path_for_id(&self, workspace_id: &str) -> Option<PathBuf> {
        let snapshot = self.live.snapshot.as_deref()?;
        snapshot
            .workspaces
            .iter()
            .find(|w| w.workspace_id == workspace_id)
            .and_then(|w| {
                (!w.new_workspace_cwd.is_empty()).then(|| PathBuf::from(&w.new_workspace_cwd))
            })
    }

    /// Root directory of the active workspace in this window, used only when a
    /// CLI caller did not name a specific workspace or pane.
    pub(crate) fn selected_workspace_path(&self) -> Option<PathBuf> {
        let snapshot = self.live.snapshot.as_deref()?;
        let focused_ws = snapshot.focused_workspace_id.as_deref()?;
        self.workspace_path_for_id(focused_ws)
    }
}

fn extract_interactions(body: &Body) -> (Vec<ParsedInteraction>, Vec<CueKind>) {
    let Body::Message(parts) = body else {
        return (Vec::new(), Vec::new());
    };
    let mut interactions = Vec::new();
    let mut cues = Vec::new();
    for part in parts {
        match part {
            Part::Interaction(parsed) => interactions.push((**parsed).clone()),
            Part::Cue(cue) => cues.push(*cue),
            _ => {}
        }
    }
    (interactions, cues)
}
