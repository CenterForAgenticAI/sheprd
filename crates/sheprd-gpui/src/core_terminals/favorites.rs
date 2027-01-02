//! Starring a herdr-core agent from its pane's menu: favorites name its
//! terminal with its core's id (`control::favorites::core_pane`), on the
//! daemon of the host whose core runs it.

use super::Host;
use crate::{
    SheprdWindow,
    agent_favorites::Starred,
    browser::{TabId, scope},
};
use sheprd_backend::TerminalId;
use sheprd_remote_control::control::favorites::core_pane;

impl super::CoreTerminals {
    /// The tab and terminal a chat key names: `core:t7` on this computer's
    /// core, `core@…` on another host's (`chat::core_pane::key_on`).
    pub(crate) fn terminal_keyed(&self, key: &str) -> Option<(TabId, TerminalId)> {
        if !key.starts_with("core:") && !key.starts_with("core@") {
            return None;
        }
        self.tabs.iter().find_map(|(tab, shown)| {
            shown
                .panes
                .terminals()
                .into_iter()
                .find(|terminal| crate::chat::core_pane::key_on(&shown.host, terminal) == key)
                .map(|terminal| (*tab, terminal.clone()))
        })
    }

    /// Translates a desktop pane key (`pane-1`, `core:t1`, `core@…`) into the
    /// phone-facing pane ID published by `sheprd-remote-control`.
    pub(crate) fn remote_pane_id(&self, key: &str) -> Option<String> {
        if !key.starts_with("core:") && !key.starts_with("core@") {
            return Some(key.to_owned());
        }
        let (tab, terminal) = self.terminal_keyed(key)?;
        if terminal.is_tmux() {
            return Some(sheprd_remote_control::control::favorites::tmux_pane(
                terminal.as_str(),
            ));
        }
        let host = self.host_of(tab);
        let core = self.backend_of(&host)?.core();
        Some(core_pane(&core.hello().core.id, terminal.as_str()))
    }

    /// Whether `key` refers to a Herdr 2 / tmux pane that still exists in an
    /// open tab or is still reported running by its backend (even when its
    /// desktop chat was set aside for room).
    pub(crate) fn has_live_pane(&self, key: &str) -> bool {
        if self.terminal_keyed(key).is_some() {
            return true;
        }
        if let Some(rest) = key.strip_prefix("core:") {
            let Ok(terminal) = TerminalId::new(rest) else {
                return false;
            };
            return self
                .reported(&Host::Local, &terminal)
                .is_some_and(|info| info.state == sheprd_backend::RunState::Running);
        }
        let Some((scope_str, terminal)) = parse_remote_core_pane_key(key) else {
            return false;
        };
        let Some(scope) = self.remote.keys().find(|s| s.as_str() == scope_str) else {
            return false;
        };
        self.reported(&Host::Remote(scope.clone()), &terminal)
            .is_some_and(|info| info.state == sheprd_backend::RunState::Running)
    }
}

fn parse_remote_core_pane_key(key: &str) -> Option<(&str, TerminalId)> {
    let rest = key.strip_prefix("core@")?;
    let (len_str, after_len) = rest.split_once(':')?;
    let len: usize = len_str.parse().ok()?;
    let scope_bytes = after_len.as_bytes().get(..len)?;
    let scope_str = std::str::from_utf8(scope_bytes).ok()?;
    let tail = after_len.get(len..)?.strip_prefix(':')?;
    let terminal = TerminalId::new(tail).ok()?;
    Some((scope_str, terminal))
}

impl SheprdWindow {
    /// Whether `pane_id` still exists as an attached chat, a set-aside resting
    /// chat, a live Herdr 2 / tmux pane, or a running Herdr 1 pane on any
    /// connected endpoint. Used so background chats keep their mobile display cards.
    pub(crate) fn has_live_display_pane(&self, pane_id: &str) -> bool {
        self.chats.pane(pane_id).is_some()
            || self.chats.has_resting(pane_id)
            || self.core_terminals.has_live_pane(pane_id)
            || self
                .live
                .snapshot
                .as_ref()
                .is_some_and(|snap| snap.panes.iter().any(|pane| pane.pane_id == pane_id))
            || self.endpoints.iter().any(|endpoint| {
                endpoint
                    .live
                    .snapshot
                    .as_ref()
                    .is_some_and(|snap| snap.panes.iter().any(|pane| pane.pane_id == pane_id))
            })
    }
    /// The key of the herdr-core pane holding the keyboard, its chat's or
    /// its terminal's, whether or not a chat view shows it.
    pub(crate) fn focused_core_key(&self, window: &gpui::Window, cx: &gpui::App) -> Option<String> {
        let (tab, terminal) = self
            .focused_core_chat(window, cx)
            .or_else(|| self.core_terminals.focused_pane(window, cx))?;
        Some(self.core_chat_key(tab, &terminal))
    }

    /// The agent a herdr-core tab's menu stars: the pane in use when it
    /// runs one, else the first that does. `None` when the tab runs none.
    pub(crate) fn core_tab_favorite(&self, tab: TabId) -> Option<Starred> {
        self.in_core_tab(tab, |terminal| self.core_pane_favorite(tab, terminal))
    }

    /// What `find` makes of `tab`'s pane in use, else of the first pane it
    /// makes anything of.
    pub(super) fn in_core_tab<T>(
        &self,
        tab: TabId,
        find: impl Fn(&TerminalId) -> Option<T>,
    ) -> Option<T> {
        let shown = self.core_terminals.tabs.get(&tab)?;
        find(&shown.active).or_else(|| shown.panes.terminals().into_iter().find_map(find))
    }

    /// The agent in `terminal` of `tab` as favorites know it, or `None`
    /// when no agent runs there or its core does not answer, as then there
    /// is no core id to name it by.
    pub(crate) fn core_pane_favorite(&self, tab: TabId, terminal: &TerminalId) -> Option<Starred> {
        let host = self.core_terminals.host_of(tab);
        let endpoint = self
            .endpoints
            .iter()
            .find(|endpoint| Host::of(&scope(endpoint)) == host)?;
        let session = self.core_terminals.session_of(&scope(endpoint))?;
        if !session
            .agents
            .iter()
            .any(|agent| agent.pane == terminal.as_str())
        {
            return None;
        }
        let key = if terminal.is_tmux() {
            sheprd_remote_control::control::favorites::tmux_pane(terminal.as_str())
        } else {
            let core = self.core_terminals.backend_of(&host)?.core();
            core_pane(&core.hello().core.id, terminal.as_str())
        };
        let favorite = self.agent_favorites.contains(&endpoint.id, &key);
        Some(Starred {
            endpoint: endpoint.id.clone(),
            key,
            favorite,
        })
    }
}
