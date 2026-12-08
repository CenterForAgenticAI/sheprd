//! Local UI state for the chat right sidebar: whether the user explicitly
//! opened an empty sidebar, whether the `Sections` customize panel is open,
//! fold state for agent panels and nested groups, and local interactive values
//! for agent-panel checkboxes, toggles, and choices.

use std::collections::HashSet;

use sheprd_chat_protocol::{RailComponent, RailPanel};

#[cfg(test)]
mod tests;

/// Bounded cap per control map so a long-lived chat pane never accumulates
/// unbounded UI state; older entries are evicted when a live control writes at
/// capacity, and entries for removed panels or controls are pruned on update.
const MAX_STATE_ENTRIES: usize = 256;

#[derive(Clone, Debug)]
struct BoundedMap<K, V> {
    entries: Vec<(K, V)>,
}

impl<K, V> Default for BoundedMap<K, V> {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
        }
    }
}

impl<K: Eq, V> BoundedMap<K, V> {
    fn get(&self, key: &K) -> Option<&V> {
        self.entries
            .iter()
            .rev()
            .find_map(|(k, v)| (k == key).then_some(v))
    }

    fn insert(&mut self, key: K, value: V) {
        if let Some(pos) = self.entries.iter().position(|(k, _)| k == &key) {
            self.entries.remove(pos);
        } else if self.entries.len() >= MAX_STATE_ENTRIES {
            self.entries.remove(0);
        }
        self.entries.push((key, value));
    }

    fn remove(&mut self, key: &K) {
        if let Some(pos) = self.entries.iter().position(|(k, _)| k == key) {
            self.entries.remove(pos);
        }
    }

    fn retain(&mut self, mut keep: impl FnMut(&K) -> bool) {
        self.entries.retain(|(k, _)| keep(k));
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.entries.len()
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct RailPanelState {
    /// True once the user explicitly clicked `◫` while the sidebar had no
    /// content, keeping it open on an empty chat until they hide it again.
    pub(crate) pinned_open: bool,
    /// Whether the inline `Sections` visibility & order panel is open.
    pub(crate) customize_open: bool,
    /// Agent panel ids the user folded (`id -> folded`).
    panel_folded: BoundedMap<String, bool>,
    /// Nested group folds keyed by `(panel_id, group_key)`.
    group_open: BoundedMap<(String, String), bool>,
    /// User-toggled interactive checkbox values keyed by `(panel_id, item_id)`.
    checks: BoundedMap<(String, String), bool>,
    /// User-toggled switch values keyed by `(panel_id, toggle_id)`.
    toggles: BoundedMap<(String, String), bool>,
    /// User-selected segmented choice values keyed by `(panel_id, choice_id)`.
    choices: BoundedMap<(String, String), String>,
}

impl RailPanelState {
    /// Drops local UI state for panels and controls that no longer exist in
    /// the transcript's active `panels`.
    pub(crate) fn retain_panels(&mut self, panels: &[RailPanel]) {
        if panels.is_empty() {
            self.panel_folded = BoundedMap::default();
            self.group_open = BoundedMap::default();
            self.checks = BoundedMap::default();
            self.toggles = BoundedMap::default();
            self.choices = BoundedMap::default();
            return;
        }
        let mut live_panels = HashSet::with_capacity(panels.len());
        let mut live_groups = HashSet::new();
        let mut live_checks = HashSet::new();
        let mut live_toggles = HashSet::new();
        let mut live_choices = HashSet::new();
        for panel in panels {
            let pid = panel.id.as_str();
            live_panels.insert(pid);
            for comp in &panel.body {
                match comp {
                    RailComponent::Checklist { items, .. } => {
                        for item in items {
                            live_checks.insert((pid, item.id.as_str()));
                        }
                    }
                    RailComponent::Group {
                        id, title, items, ..
                    } => {
                        let gkey = id.as_deref().unwrap_or(title.as_str());
                        live_groups.insert((pid, gkey));
                        for item in items {
                            live_checks.insert((pid, item.id.as_str()));
                        }
                    }
                    RailComponent::Toggle { id, .. } => {
                        live_toggles.insert((pid, id.as_str()));
                    }
                    RailComponent::Choice { id, .. } => {
                        live_choices.insert((pid, id.as_str()));
                    }
                    _ => {}
                }
            }
        }
        self.panel_folded
            .retain(|pid| live_panels.contains(pid.as_str()));
        self.group_open
            .retain(|(pid, gid)| live_groups.contains(&(pid.as_str(), gid.as_str())));
        self.checks
            .retain(|(pid, cid)| live_checks.contains(&(pid.as_str(), cid.as_str())));
        self.toggles
            .retain(|(pid, tid)| live_toggles.contains(&(pid.as_str(), tid.as_str())));
        self.choices
            .retain(|(pid, cid)| live_choices.contains(&(pid.as_str(), cid.as_str())));
    }

    pub(crate) fn is_panel_open(&self, panel_id: &str) -> bool {
        !self
            .panel_folded
            .get(&panel_id.to_owned())
            .copied()
            .unwrap_or(false)
    }

    pub(crate) fn toggle_panel(&mut self, panel_id: &str) {
        let next_folded = self.is_panel_open(panel_id);
        let key = panel_id.to_owned();
        if next_folded {
            self.panel_folded.insert(key, true);
        } else {
            self.panel_folded.remove(&key);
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
        let next = !self.is_group_open(panel_id, group_key, default_open);
        let key = (panel_id.to_owned(), group_key.to_owned());
        if next == default_open {
            self.group_open.remove(&key);
        } else {
            self.group_open.insert(key, next);
        }
    }

    pub(crate) fn is_checked(&self, panel_id: &str, item_id: &str, default: bool) -> bool {
        self.checks
            .get(&(panel_id.to_owned(), item_id.to_owned()))
            .copied()
            .unwrap_or(default)
    }

    pub(crate) fn toggle_check(&mut self, panel_id: &str, item_id: &str, default: bool) {
        let next = !self.is_checked(panel_id, item_id, default);
        let key = (panel_id.to_owned(), item_id.to_owned());
        if next == default {
            self.checks.remove(&key);
        } else {
            self.checks.insert(key, next);
        }
    }

    pub(crate) fn is_toggled(&self, panel_id: &str, toggle_id: &str, default: bool) -> bool {
        self.toggles
            .get(&(panel_id.to_owned(), toggle_id.to_owned()))
            .copied()
            .unwrap_or(default)
    }

    pub(crate) fn toggle_switch(&mut self, panel_id: &str, toggle_id: &str, default: bool) {
        let next = !self.is_toggled(panel_id, toggle_id, default);
        let key = (panel_id.to_owned(), toggle_id.to_owned());
        if next == default {
            self.toggles.remove(&key);
        } else {
            self.toggles.insert(key, next);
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
        self.choices.insert(key, value);
    }
}
