//! Pace simultaneous history replays. Rebuild the plan from live views on
//! each pass so a tab selected mid-restore immediately jumps the queue and
//! closed panes leave no queued work behind.
use super::{Host, SheprdWindow, TabId, TabPanes, TerminalId};
use crate::browser::Shown;
use gpui::{App, Context};
use std::collections::{HashMap, HashSet};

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

type Pane = (TabId, TerminalId);

#[derive(Default)]
struct Restore {
    visible: HashSet<Pane>,
    pending: HashMap<Host, usize>,
}

impl Restore {
    fn show(&mut self, tab: TabId, shown: &TabPanes) {
        self.visible.extend(
            shown
                .drawn_at(crate::motion::now())
                .into_iter()
                .map(|id| (tab, id.clone())),
        );
    }

    // Retain only keys which still need work. A failed retry goes behind
    // waiting panes, regardless of the iteration order of the views map.
    fn order(
        &self,
        mut waiting: Vec<Pane>,
        candidates: Vec<Pane>,
    ) -> impl Iterator<Item = Pane> + use<> {
        let mut new: HashSet<_> = candidates.into_iter().collect();
        waiting.retain(|key| new.remove(key));
        let (front, back): (Vec<_>, Vec<_>) = waiting
            .into_iter()
            .chain(new)
            .partition(|key| self.visible.contains(key));
        front.into_iter().chain(back)
    }

    fn available(&self, key: &Pane, host: &Host) -> bool {
        self.visible.contains(key) || self.pending.get(host).copied().unwrap_or(0) < PER_HOST
    }

    fn started(&mut self, host: Host) {
        *self.pending.entry(host).or_default() += 1;
    }
}

impl SheprdWindow {
    pub(super) fn restore_core_views(&mut self, mut candidates: Vec<Pane>, cx: &mut Context<Self>) {
        // The stand-in shell has no tab and always types.
        if let Some(view) = self
            .core_fallback_view()
            .filter(|view| view.read(cx).ready_to_relink())
        {
            let id = view.read(cx).terminal().clone();
            self.start_core_view(None, id, Host::Local, None, cx);
        }
        let terminals = &self.core_terminals;
        candidates.extend(
            terminals
                .views
                .iter()
                .filter(|(_, view)| view.read(cx).ready_to_relink())
                .map(|(key, _)| key.clone()),
        );
        if candidates.is_empty() {
            self.core_terminals.restore_waiting.clear();
            return;
        }

        let mut plan = Restore::default();
        for slot in self.group_slots() {
            if let Shown::Page(tab) = self.group_shown(slot.id, cx)
                && let Some(shown) = terminals.tabs.get(&tab)
            {
                plan.show(tab, shown);
            }
        }
        if let Some(tab) = terminals.focus_wanted
            && let Some(shown) = terminals.tabs.get(&tab)
        {
            plan.visible.insert((tab, shown.active.clone()));
        }
        for ((tab, _), view) in &terminals.views {
            if view.read(cx).restoring() {
                plan.started(terminals.host_of(*tab));
            }
        }

        let previous = terminals.last_single_size(cx);
        let waiting = std::mem::take(&mut self.core_terminals.restore_waiting);
        for key in plan.order(waiting, candidates) {
            let host = self.core_terminals.host_of(key.0);
            if !plan.available(&key, &host) {
                self.core_terminals.restore_waiting.push(key);
                continue;
            }
            let size = previous.filter(|_| plan.visible.contains(&key));
            if self.start_core_view(Some(key.0), key.1, host.clone(), size, cx) {
                plan.started(host);
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::browser::{Location, Scope};
    use crate::core_terminals::panes::{Axis, Panes};

    fn pane(n: u64) -> Pane {
        (TabId::test(n), TerminalId::new(format!("t{n}")).unwrap())
    }

    #[test]
    fn selection_bypasses_a_full_host_and_retries_cannot_starve_waiters() {
        let mut plan = Restore::default();
        plan.visible.insert(pane(120));
        let candidates = || (1..=120).map(pane).collect();
        let mut waiting = Vec::new();
        let mut seen = HashSet::new();
        for round in 0..30 {
            plan.pending.clear();
            // Even if every previously admitted pane fails and is
            // immediately eligible again, each original waiter gets a turn.
            let mut ordered = plan.order(std::mem::take(&mut waiting), candidates());
            if round == 0 {
                assert_eq!(ordered.next(), Some(pane(120)));
                plan.started(Host::Local);
                seen.insert(pane(120));
            }
            for key in ordered {
                if plan.available(&key, &Host::Local) {
                    seen.insert(key);
                    plan.started(Host::Local);
                } else {
                    waiting.push(key);
                }
            }
            assert_eq!(waiting.len(), 120 - PER_HOST);
            assert!(plan.available(&waiting[0], &Host::Remote(Scope::endpoint("host"))));
            plan.visible.clear();
        }
        assert_eq!(seen.len(), 120);
        plan.visible.insert(waiting[0].clone());
        assert!(plan.available(&waiting[0], &Host::Local));
        assert!(!plan.available(&waiting[1], &Host::Local));
        assert_eq!(
            plan.order(waiting, vec![pane(5)]).collect::<Vec<_>>(),
            [pane(5)]
        );
    }

    #[test]
    fn only_the_zoomed_pane_bypasses_a_full_host() {
        let mut panes = Panes::single(pane(1).1);
        for i in 2..=16 {
            panes.split(&pane(i - 1).1, Axis::Row, pane(i).1).unwrap();
        }
        let mut location = Location::core_terminal(panes, false);
        if let Location::CoreTerminal { zoomed, active, .. } = &mut location {
            *zoomed = Some(pane(16).1);
            *active = zoomed.clone();
        }
        let shown = TabPanes::restore(Host::Local, &location).unwrap();
        let mut plan = Restore::default();
        plan.show(TabId::test(1), &shown);
        plan.pending.insert(Host::Local, PER_HOST);
        assert!(!plan.available(&pane(1), &Host::Local));
        assert!(plan.available(&(TabId::test(1), pane(16).1), &Host::Local));
    }
}
