//! Local UI state for the chat right sidebar: whether the user explicitly
//! opened an empty sidebar, whether the `Sections` customize panel is open,
//! fold state for agent panels and nested groups, and local interactive values
//! for agent-panel checkboxes, toggles, and choices.

use std::collections::HashMap;

/// Bounded caps so a long-lived chat pane never accumulates unbounded UI state.
const MAX_STATE_ENTRIES: usize = 256;

#[derive(Clone, Debug, Default)]
pub(crate) struct RailPanelState {
    /// True once the user explicitly clicked `◫` while the sidebar had no
    /// content, keeping it open on an empty chat until they hide it again.
    pub(crate) pinned_open: bool,
    /// Whether the inline `Sections` visibility & order panel is open.
    pub(crate) customize_open: bool,
    /// Agent panel ids the user folded (`id -> folded`).
    panel_folded: HashMap<String, bool>,
    /// Nested group folds keyed by `(panel_id, group_key)`.
    group_open: HashMap<(String, String), bool>,
    /// User-toggled interactive checkbox values keyed by `(panel_id, item_id)`.
    checks: HashMap<(String, String), bool>,
    /// User-toggled switch values keyed by `(panel_id, toggle_id)`.
    toggles: HashMap<(String, String), bool>,
    /// User-selected segmented choice values keyed by `(panel_id, choice_id)`.
    choices: HashMap<(String, String), String>,
}

impl RailPanelState {
    pub(crate) fn is_panel_open(&self, panel_id: &str) -> bool {
        !self.panel_folded.get(panel_id).copied().unwrap_or(false)
    }

    pub(crate) fn toggle_panel(&mut self, panel_id: &str) {
        let open = self.is_panel_open(panel_id);
        if self.panel_folded.len() < MAX_STATE_ENTRIES || self.panel_folded.contains_key(panel_id) {
            self.panel_folded.insert(panel_id.to_owned(), open);
        }
    }

    pub(crate) fn is_group_open(
        &self,
        panel_id: &str,
        group_key: &str,
        default_open: bool,
    ) -> bool {
        self.group_open
            .get(&(panel_id.to_owned(), group_key.to_owned()))
            .copied()
            .unwrap_or(default_open)
    }

    pub(crate) fn toggle_group(&mut self, panel_id: &str, group_key: &str, default_open: bool) {
        let current = self.is_group_open(panel_id, group_key, default_open);
        let key = (panel_id.to_owned(), group_key.to_owned());
        if self.group_open.len() < MAX_STATE_ENTRIES || self.group_open.contains_key(&key) {
            self.group_open.insert(key, !current);
        }
    }

    pub(crate) fn is_checked(&self, panel_id: &str, item_id: &str, default: bool) -> bool {
        self.checks
            .get(&(panel_id.to_owned(), item_id.to_owned()))
            .copied()
            .unwrap_or(default)
    }

    pub(crate) fn toggle_check(&mut self, panel_id: &str, item_id: &str, default: bool) {
        let current = self.is_checked(panel_id, item_id, default);
        let key = (panel_id.to_owned(), item_id.to_owned());
        if self.checks.len() < MAX_STATE_ENTRIES || self.checks.contains_key(&key) {
            self.checks.insert(key, !current);
        }
    }

    pub(crate) fn is_toggled(&self, panel_id: &str, toggle_id: &str, default: bool) -> bool {
        self.toggles
            .get(&(panel_id.to_owned(), toggle_id.to_owned()))
            .copied()
            .unwrap_or(default)
    }

    pub(crate) fn toggle_switch(&mut self, panel_id: &str, toggle_id: &str, default: bool) {
        let current = self.is_toggled(panel_id, toggle_id, default);
        let key = (panel_id.to_owned(), toggle_id.to_owned());
        if self.toggles.len() < MAX_STATE_ENTRIES || self.toggles.contains_key(&key) {
            self.toggles.insert(key, !current);
        }
    }

    pub(crate) fn choice<'a>(
        &'a self,
        panel_id: &str,
        choice_id: &str,
        default: &'a str,
    ) -> &'a str {
        self.choices
            .get(&(panel_id.to_owned(), choice_id.to_owned()))
            .map(String::as_str)
            .unwrap_or(default)
    }

    pub(crate) fn set_choice(&mut self, panel_id: &str, choice_id: &str, value: String) {
        let key = (panel_id.to_owned(), choice_id.to_owned());
        if self.choices.len() < MAX_STATE_ENTRIES || self.choices.contains_key(&key) {
            self.choices.insert(key, value);
        }
    }
}
