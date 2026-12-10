//! Pure bounded Back/Forward trail for one window.
//!
//! Tracks every place the user can visit in a window — Activity Bar screens,
//! Mod apps, Herdr 1 panes, herdr-core / tmux panes, fallback shells, client
//! tabs (browser, review, code, editor, files, devices, machines), and kept
//! workspaces — across tabs, split groups, workspaces, and hosts.

use crate::{browser::TabId, endpoint::Step, sidebar::ActivityPanel};
use sheprd_backend::TerminalId;
use std::collections::VecDeque;

/// Maximum number of stops kept in the trail; older entries fall off the front.
pub(crate) const LIMIT: usize = 100;

/// One navigable place in a window.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Stop {
    /// A full-body Activity Bar section (never `ActivityPanel::Workspaces`,
    /// which resolves to one of the workspace stops below).
    Activity(ActivityPanel),
    /// A mod's full-body app picked from the Activity Bar.
    ModApp(String),
    /// A Herdr 1 terminal pane on `endpoint` for daemon `boot`.
    HerdrPane {
        endpoint: String,
        boot: String,
        pane: String,
    },
    /// A herdr-core (Herdr 2 / tmux) pane inside a `CoreTerminal` tab.
    CorePane {
        endpoint: String,
        workspace: String,
        tab: TabId,
        terminal: TerminalId,
    },
    /// The standalone herdr-core fallback shell when Herdr 1 is unavailable.
    CoreShell {
        endpoint: String,
        terminal: TerminalId,
    },
    /// Any other client-managed tab (web, local/host file, review, code,
    /// editor, devices, demo journal, virtual machine, or a core tab without
    /// a spawned terminal yet).
    PageTab {
        endpoint: String,
        workspace: String,
        tab: TabId,
    },
    /// A kept workspace (Herdr 2 / tmux) currently showing no tab.
    KeptWorkspace { endpoint: String, workspace: String },
    /// The Workspaces view when no specific pane, tab, or kept workspace is
    /// currently loaded (for example, while connecting or in an empty state).
    Workspaces,
}

impl Stop {
    /// Whether this stop lives inside the Workspaces body (as opposed to an
    /// Activity Bar section or Mod app).
    pub(crate) fn is_workspace_stop(&self) -> bool {
        !matches!(self, Self::Activity(_) | Self::ModApp(_))
    }
}

/// Follow-up work after an async Herdr 1 focus request lands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum PendingReveal {
    /// Ensure the Herdr tab holding `pane` is uncovered if a page tab sat over it.
    HerdrPane { endpoint: String, pane: String },
    /// Once `workspace` is in front on `endpoint`, show `tab` and focus `terminal`.
    CorePane {
        endpoint: String,
        workspace: String,
        tab: TabId,
        terminal: TerminalId,
    },
    /// Once `workspace` is in front on `endpoint`, show `tab`.
    PageTab {
        endpoint: String,
        workspace: String,
        tab: TabId,
    },
}

#[derive(Debug, Default)]
pub(crate) struct Trail {
    entries: VecDeque<Stop>,
    /// Index of the entry the window is currently at.
    cursor: usize,
    /// Index of an async travel currently in flight. Until it lands, repeated
    /// Back/Forward steps continue from here and arriving at this stop moves
    /// `cursor` without discarding forward entries.
    travel: Option<usize>,
    /// Unchanged intermediate stop already visible on the daemon right after
    /// leaving an overlay/Activity screen for an async jump. Ignored while the
    /// jump is still in flight so it does not cancel `travel` or pollute history.
    departed: Option<Stop>,
    /// Follow-up reveal to complete once an async Herdr navigation arrives.
    pending_reveal: Option<PendingReveal>,
    /// True while `travel_to` is synchronously executing a jump, suppressing
    /// intermediate `observe` calls until `travel_to` finishes.
    in_travel: bool,
}

impl Trail {
    /// Records the window's current stop. `None` (such as between connections)
    /// leaves the trail intact.
    ///
    /// `navigating` reports whether a Herdr focus request is still in flight.
    /// Once no navigation is in flight, an unsettled travel is cleared so later
    /// steps start from where the window actually ended up.
    pub(crate) fn observe(&mut self, stop: Option<Stop>, navigating: bool) {
        if self.in_travel {
            return;
        }
        if navigating && self.travel.is_some() && stop.is_some() && self.departed == stop {
            return;
        }
        if let Some(stop) = stop {
            self.record(stop);
        }
        if !navigating {
            self.travel = None;
            self.departed = None;
            self.pending_reveal = None;
        }
    }

    pub(crate) fn set_in_travel(&mut self, active: bool) {
        self.in_travel = active;
    }

    pub(crate) fn is_in_travel(&self) -> bool {
        self.in_travel
    }

    fn record(&mut self, stop: Stop) {
        if self.entries.is_empty() {
            self.entries.push_back(stop);
            self.cursor = 0;
            self.travel = None;
            self.departed = None;
            self.pending_reveal = None;
            return;
        }
        if self.entries.get(self.cursor) == Some(&stop) {
            if self.travel == Some(self.cursor) {
                self.travel = None;
                self.departed = None;
                self.pending_reveal = None;
            }
            return;
        }
        // Upgrade an empty Workspaces placeholder in place once a concrete
        // workspace stop (pane, tab, or kept workspace) loads there, rather
        // than leaving a redundant empty entry behind it.
        if self.travel.is_none()
            && self.entries.get(self.cursor) == Some(&Stop::Workspaces)
            && stop.is_workspace_stop()
        {
            if let Some(slot) = self.entries.get_mut(self.cursor) {
                *slot = stop;
            }
            return;
        }
        if let Some(index) = self.travel.take()
            && self.entries.get(index) == Some(&stop)
        {
            self.cursor = index;
            self.departed = None;
            self.pending_reveal = None;
            return;
        }
        // Somewhere new: like a browser, truncate whatever was ahead.
        self.departed = None;
        self.pending_reveal = None;
        self.entries.truncate(self.cursor + 1);
        self.entries.push_back(stop);
        if self.entries.len() > LIMIT {
            self.entries.pop_front();
        }
        self.cursor = self.entries.len() - 1;
    }

    /// Completes a synchronous travel to `index`, preserving forward history.
    pub(crate) fn land(&mut self, index: usize) {
        if index < self.entries.len() {
            self.cursor = index;
            self.travel = None;
            self.departed = None;
            self.pending_reveal = None;
        }
    }

    /// Marks an async travel to `index` as in flight.
    pub(crate) fn begin(
        &mut self,
        index: usize,
        departed: Option<Stop>,
        reveal: Option<PendingReveal>,
    ) {
        if index < self.entries.len() {
            self.travel = Some(index);
            self.departed = departed.filter(|stop| self.entries.get(index) != Some(stop));
            self.pending_reveal = reveal;
        }
    }

    /// Clears any in-flight travel without changing `cursor`.
    pub(crate) fn cancel_travel(&mut self) {
        self.travel = None;
        self.departed = None;
        self.pending_reveal = None;
    }

    /// Clears all entries and resets the trail.
    #[cfg(test)]
    pub(crate) fn clear(&mut self) {
        *self = Self::default();
    }

    pub(crate) fn travel_index(&self) -> Option<usize> {
        self.travel
    }

    pub(crate) fn pending_reveal(&self) -> Option<&PendingReveal> {
        self.pending_reveal.as_ref()
    }

    pub(crate) fn clear_pending_reveal(&mut self) {
        self.pending_reveal = None;
    }

    pub(crate) fn entry(&self, index: usize) -> Option<&Stop> {
        self.entries.get(index)
    }

    /// The nearest reachable stop in `step`'s direction that differs from `current`.
    pub(crate) fn peek<F>(
        &self,
        step: Step,
        current: Option<&Stop>,
        usable: F,
    ) -> Option<(usize, &Stop)>
    where
        F: Fn(&Stop) -> bool,
    {
        if self.entries.is_empty() {
            return None;
        }
        let from = self
            .travel
            .unwrap_or(self.cursor)
            .min(self.entries.len() - 1);
        let matches = |&index: &usize| {
            self.entries
                .get(index)
                .is_some_and(|stop| current != Some(stop) && usable(stop))
        };
        let index = match step {
            Step::Back => (0..from).rev().find(matches)?,
            Step::Forward => (from + 1..self.entries.len()).find(matches)?,
        };
        Some((index, self.entries.get(index)?))
    }

    /// Up to `max` reachable stops in `step`'s direction (nearest first),
    /// skipping unreachable stops and collapsing consecutive duplicates that
    /// became adjacent after closed stops were skipped.
    pub(crate) fn list<F>(
        &self,
        step: Step,
        current: Option<&Stop>,
        usable: F,
        max: usize,
    ) -> Vec<(usize, &Stop)>
    where
        F: Fn(&Stop) -> bool,
    {
        if self.entries.is_empty() || max == 0 {
            return Vec::new();
        }
        let from = self
            .travel
            .unwrap_or(self.cursor)
            .min(self.entries.len() - 1);
        let mut items: Vec<(usize, &Stop)> = Vec::new();
        let mut push_if_valid = |index: usize| {
            if items.len() >= max {
                return;
            }
            let Some(stop) = self.entries.get(index) else {
                return;
            };
            if !usable(stop) {
                return;
            }
            if items.is_empty() && current == Some(stop) {
                return;
            }
            if items.last().is_some_and(|(_, prev)| *prev == stop) {
                return;
            }
            items.push((index, stop));
        };
        match step {
            Step::Back => {
                for index in (0..from).rev() {
                    push_if_valid(index);
                }
            }
            Step::Forward => {
                for index in from + 1..self.entries.len() {
                    push_if_valid(index);
                }
            }
        }
        items
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn herdr(pane: &str) -> Stop {
        Stop::HerdrPane {
            endpoint: "local".into(),
            boot: "boot-1".into(),
            pane: pane.into(),
        }
    }

    fn page(id: u64) -> Stop {
        Stop::PageTab {
            endpoint: "local".into(),
            workspace: "w0".into(),
            tab: TabId::test(id),
        }
    }

    #[test]
    fn walks_back_and_forward_across_mixed_stops() {
        let mut trail = Trail::default();
        let stops = [
            herdr("p1"),
            page(1),
            Stop::Activity(ActivityPanel::Overview),
            Stop::Activity(ActivityPanel::Usage),
            Stop::ModApp("notes".into()),
        ];
        for stop in &stops {
            trail.observe(Some(stop.clone()), false);
        }
        assert_eq!(trail.peek(Step::Forward, Some(&stops[4]), |_| true), None);

        // Walk back to the beginning synchronously.
        for i in (0..4).rev() {
            let (idx, target) = trail
                .peek(Step::Back, Some(&stops[i + 1]), |_| true)
                .unwrap();
            assert_eq!(idx, i);
            assert_eq!(target, &stops[i]);
            trail.land(idx);
        }
        assert_eq!(trail.peek(Step::Back, Some(&stops[0]), |_| true), None);

        // Walk forward all the way back to ModApp.
        for i in 1..stops.len() {
            let (idx, target) = trail
                .peek(Step::Forward, Some(&stops[i - 1]), |_| true)
                .unwrap();
            assert_eq!(idx, i);
            assert_eq!(target, &stops[i]);
            trail.land(idx);
        }
        assert_eq!(trail.peek(Step::Forward, Some(&stops[4]), |_| true), None);
    }

    #[test]
    fn new_visit_truncates_forward_entries() {
        let mut trail = Trail::default();
        trail.observe(Some(herdr("a")), false);
        trail.observe(Some(herdr("b")), false);
        trail.observe(Some(herdr("c")), false);
        trail.land(1);
        trail.observe(Some(Stop::Activity(ActivityPanel::Security)), false);

        assert_eq!(
            trail.peek(
                Step::Forward,
                Some(&Stop::Activity(ActivityPanel::Security)),
                |_| true
            ),
            None
        );
        assert_eq!(
            trail.peek(
                Step::Back,
                Some(&Stop::Activity(ActivityPanel::Security)),
                |_| true
            ),
            Some((1, &herdr("b")))
        );
    }

    #[test]
    fn async_travel_continues_from_pending_and_preserves_forward() {
        let mut trail = Trail::default();
        for p in ["a", "b", "c"] {
            trail.observe(Some(herdr(p)), false);
        }
        let (idx, _) = trail.peek(Step::Back, Some(&herdr("c")), |_| true).unwrap();
        assert_eq!(idx, 1);
        trail.begin(idx, None, None);

        // Second Back while first is still in flight steps from 1 -> 0.
        let (idx2, stop2) = trail.peek(Step::Back, Some(&herdr("c")), |_| true).unwrap();
        assert_eq!(idx2, 0);
        assert_eq!(stop2, &herdr("a"));
        trail.begin(idx2, None, None);

        // Old snapshot arriving while navigating does not disturb the travel.
        trail.observe(Some(herdr("c")), true);
        assert_eq!(trail.travel_index(), Some(0));

        // Destination arrives: cursor moves to 0, Forward still has b -> c.
        trail.observe(Some(herdr("a")), false);
        assert_eq!(
            trail.peek(Step::Forward, Some(&herdr("a")), |_| true),
            Some((1, &herdr("b")))
        );
    }

    #[test]
    fn pending_jump_from_activity_ignores_underlying_pane_until_settled() {
        let mut trail = Trail::default();
        trail.observe(Some(herdr("a")), false);
        trail.observe(Some(herdr("b")), false);
        trail.observe(Some(Stop::Activity(ActivityPanel::Overview)), false);

        // From Overview (cursor 2), jump straight to "a" (index 0) while the
        // underlying daemon still shows "b".
        trail.begin(
            0,
            Some(herdr("b")),
            Some(PendingReveal::HerdrPane {
                endpoint: "local".into(),
                pane: "a".into(),
            }),
        );

        // Intermediate observation sees underlying "b" before the daemon answers:
        // travel and pending_reveal remain intact.
        trail.observe(Some(herdr("b")), true);
        assert_eq!(trail.travel_index(), Some(0));
        assert!(trail.pending_reveal().is_some());

        // Destination "a" arrives: cursor lands at 0 and forward keeps b -> Overview.
        trail.observe(Some(herdr("a")), false);
        assert_eq!(trail.travel_index(), None);
        assert_eq!(
            trail.peek(Step::Forward, Some(&herdr("a")), |_| true),
            Some((1, &herdr("b")))
        );
    }

    #[test]
    fn newer_user_choice_cancels_pending_jump_from_activity() {
        let mut trail = Trail::default();
        trail.observe(Some(herdr("a")), false);
        trail.observe(Some(herdr("b")), false);
        trail.observe(Some(Stop::Activity(ActivityPanel::Overview)), false);

        trail.begin(0, Some(herdr("b")), None);
        trail.observe(Some(herdr("b")), true);
        assert_eq!(trail.travel_index(), Some(0));

        // User picks Usage while "a" is still in flight: cancels the jump and
        // appends Usage after Overview.
        trail.observe(Some(Stop::Activity(ActivityPanel::Usage)), true);
        assert_eq!(trail.travel_index(), None);
        assert_eq!(
            trail.peek(
                Step::Back,
                Some(&Stop::Activity(ActivityPanel::Usage)),
                |_| true
            ),
            Some((2, &Stop::Activity(ActivityPanel::Overview)))
        );
    }

    #[test]
    fn skips_unreachable_entries_and_collapses_adjacent_duplicates_in_list() {
        let mut trail = Trail::default();
        trail.observe(Some(herdr("a")), false);
        trail.observe(Some(page(9)), false);
        trail.observe(Some(herdr("a")), false);
        trail.observe(Some(Stop::Activity(ActivityPanel::Overview)), false);

        // Page 9 closed: Back from Overview should list herdr("a") once, not twice.
        let list = trail.list(
            Step::Back,
            Some(&Stop::Activity(ActivityPanel::Overview)),
            |stop| *stop != page(9),
            20,
        );
        assert_eq!(list, vec![(2, &herdr("a"))]);
    }

    #[test]
    fn bounds_trail_to_limit() {
        let mut trail = Trail::default();
        for i in 0..LIMIT + 15 {
            trail.observe(Some(herdr(&format!("p{i}"))), false);
        }
        assert_eq!(trail.entries.len(), LIMIT);
        assert_eq!(trail.entries.front(), Some(&herdr("p15")));
        assert_eq!(trail.cursor, LIMIT - 1);
    }
}
