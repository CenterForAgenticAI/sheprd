//! Pace simultaneous history replays. Rebuild the plan from live views on
//! each pass so a tab selected mid-restore immediately jumps the queue and
//! closed panes leave no queued work behind.
use super::{Host, SheprdWindow, TabId};
use crate::browser::Shown;
use gpui::App;
use std::collections::HashMap;

const PER_HOST: usize = 4;

impl crate::core_terminals::CoreTerminals {
    // Switching between single panes usually preserves the exact grid.
    // Starting there avoids replaying at 80x24 and then reflowing the
    // entire history. The view still corrects any mismatch during layout.
    pub(super) fn last_single_size(&self, cx: &App) -> Option<sheprd_backend::Size> {
        let key = self.shown.as_ref()?;
        let view = self.views.get(key)?;
        if self.drawn.len() != 1 || !self.shows(view) || self.tabs.get(&key.0)?.panes.count() != 1 {
            return None;
        }
        view.read(cx).size()
    }
}

#[derive(Default)]
pub(super) struct Restore {
    visible: Vec<TabId>,
    pending: HashMap<Host, usize>,
}

impl Restore {
    pub(super) fn new(window: &SheprdWindow, cx: &App) -> Self {
        let mut plan = Self::default();
        for slot in window.group_slots() {
            if let Shown::Page(tab) = window.group_shown(slot.id, cx) {
                plan.visible.push(tab);
            }
        }
        let terminals = &window.core_terminals;
        plan.visible.extend(terminals.focus_wanted);
        for ((tab, _), view) in &terminals.views {
            if view.read(cx).restoring() {
                *plan.pending.entry(terminals.host_of(*tab)).or_default() += 1;
            }
        }
        plan
    }

    pub(super) fn background(&self, tab: TabId) -> bool {
        !self.visible.contains(&tab)
    }

    pub(super) fn start(&mut self, tab: TabId, host: &Host) -> bool {
        if self.background(tab) && self.pending.get(host).copied().unwrap_or(0) >= PER_HOST {
            return false;
        }
        *self.pending.entry(host.clone()).or_default() += 1;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selected_tab_leads_and_can_change_while_120_panes_restore() {
        let mut plan = Restore::default();
        let mut tabs: Vec<_> = (1..=120).map(TabId::test).collect();
        plan.visible.push(tabs[119]);
        tabs.sort_by_key(|tab| plan.background(*tab));
        let first: Vec<_> = tabs
            .into_iter()
            .filter(|tab| plan.start(*tab, &Host::Local))
            .collect();
        assert_eq!(first.len(), PER_HOST);
        assert_eq!(first[0], TabId::test(120));
        plan.visible = vec![TabId::test(90)];
        assert!(plan.start(TabId::test(90), &Host::Local));
        assert!(!plan.start(TabId::test(91), &Host::Local));
    }
}
