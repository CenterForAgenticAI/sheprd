//! Work's independent request namespace. A new connection suppresses its
//! first snapshot; unseen terminals and read-only mirrors never gain authority.
use super::{CoreTerminals, Host, TabPanes, requests::LabelRequests};
use crate::{
    SheprdWindow,
    browser::{Scope, Store},
};
use gpui::App;
use sheprd_backend::TerminalId;
use sheprd_control_protocol::protocol::work::remote::request_id;
use std::{collections::HashSet, time::Instant};

const MAX_SEEN: usize = 512;

#[derive(Default)]
pub(super) struct Seen {
    backend: Option<sheprd_core_client::CoreBackend>,
    connected_at: Option<Instant>,
    known: Option<HashSet<(TerminalId, String)>>,
    saturated: bool,
}

impl Seen {
    fn pause(&mut self, now: Instant) {
        self.known = None;
        self.connected_at = Some(now);
    }

    fn fresh(&self, read: Option<Instant>) -> bool {
        read.zip(self.connected_at)
            .is_some_and(|(read, connected)| read > connected)
    }

    fn take(&mut self, listed: HashSet<(TerminalId, String)>) -> HashSet<(TerminalId, String)> {
        if self.saturated || listed.len() > MAX_SEEN {
            // Do not forget an unrecorded request and later replay it when
            // capacity returns. A new connection starts with a fresh baseline.
            self.saturated = true;
            return HashSet::new();
        }
        let new = self
            .known
            .as_ref()
            .map(|known| listed.difference(known).cloned().collect())
            .unwrap_or_default();
        self.known = Some(listed);
        new
    }
}

impl CoreTerminals {
    pub(crate) fn drives_work_terminal(&self, scope: &Scope, terminal: &TerminalId) -> bool {
        let host = Host::Remote(scope.clone());
        self.tabs
            .values()
            .any(|shown| shown.host == host && !shown.observe && shown.panes.contains(terminal))
    }

    /// The remote terminals that carry a request while no tab this window
    /// has read drives them.
    fn undriven_requests(&self) -> Vec<(Scope, TerminalId)> {
        self.remote
            .iter()
            .flat_map(|(scope, remote)| {
                remote
                    .infos
                    .core_terminals()
                    .filter(|info| info.labels.keys().any(|name| request_id(name).is_some()))
                    .filter(|info| !self.drives_work_terminal(scope, &info.id))
                    .map(|info| (scope.clone(), info.id.clone()))
            })
            .take(MAX_SEEN)
            .collect()
    }

    /// Requests new since the last call. `saved` says whether a saved tab
    /// drives a terminal of a host: such a host is watched even before the
    /// window has read any of its tabs, so the first request from one is not
    /// taken for one left over from before.
    pub(crate) fn work_label_requests(
        &mut self,
        saved: impl Fn(&Scope) -> bool,
    ) -> Vec<LabelRequests> {
        let mut found = Vec::new();
        for (scope, remote) in &mut self.remote {
            let Some(backend) = remote
                .hub
                .backend()
                .filter(|backend| !backend.core().is_lost())
            else {
                remote.work_requests = Seen::default();
                continue;
            };
            if remote
                .work_requests
                .backend
                .as_ref()
                .is_none_or(|known| !std::ptr::eq(known.core(), backend.core()))
            {
                remote.work_requests = Seen {
                    backend: Some(backend.clone()),
                    connected_at: Some(Instant::now()),
                    ..Default::default()
                };
            }
            let host = Host::Remote(scope.clone());
            if !self
                .tabs
                .values()
                .any(|shown| shown.host == host && !shown.observe)
                && !saved(scope)
            {
                // A host with no driving tabs is not polled. Reopening one
                // must baseline its first fresh list, not execute requests
                // accumulated while the window was not observing the host.
                remote.work_requests.pause(Instant::now());
                continue;
            }
            // A retained list from a lost connection cannot establish the
            // new baseline. Wait for a list asked on this connection.
            if !remote.work_requests.fresh(remote.infos.core_read_at()) {
                continue;
            }
            let listed = remote
                .infos
                .core_terminals()
                .flat_map(|info| {
                    info.labels
                        .keys()
                        .filter(|name| request_id(name).is_some())
                        .map(|name| (info.id.clone(), name.clone()))
                })
                .take(MAX_SEEN + 1)
                .collect();
            let new = remote.work_requests.take(listed);
            for info in remote.infos.core_terminals() {
                let tokens: Vec<_> = info
                    .labels
                    .iter()
                    .filter(|(name, _)| new.contains(&(info.id.clone(), (*name).clone())))
                    .map(|(name, value)| (name.clone(), value.clone()))
                    .collect();
                if tokens.is_empty() {
                    continue;
                }
                let shown = self.tabs.iter().find(|(_, shown)| {
                    shown.host == host && !shown.observe && shown.panes.contains(&info.id)
                });
                if let Some((tab, _)) = shown {
                    found.push(LabelRequests {
                        scope: scope.clone(),
                        tab: *tab,
                        terminal: info.id.clone(),
                        tokens,
                        presence: Default::default(),
                    });
                }
            }
        }
        found
    }
}

/// The driving layout `tab` was saved with, if it holds core terminals.
fn driving(tab: &crate::browser::Tab) -> Option<TabPanes> {
    TabPanes::restore(Host::of(&tab.scope), tab.location.as_ref()?).filter(|tab| !tab.observe)
}

impl SheprdWindow {
    /// Whether this window answers requests from `terminal`: a tab it has read
    /// drives it, or a saved one does that it takes up on its next look
    /// ([`Self::new_work_requests`]).
    pub(crate) fn answers_work_terminal(
        &self,
        scope: &Scope,
        terminal: &TerminalId,
        cx: &App,
    ) -> bool {
        self.core_terminals.drives_work_terminal(scope, terminal)
            || self.core_terminals.remote.get(scope).is_some_and(|remote| {
                remote
                    .hub
                    .backend()
                    .is_some_and(|backend| !backend.core().is_lost())
            }) && cx.try_global::<Store>().is_some_and(|store| {
                store
                    .in_scope(scope)
                    .filter_map(driving)
                    .any(|tab| tab.panes.contains(terminal))
            })
    }

    /// The new work requests of every host's terminals in saved tabs. Tabs are
    /// read lazily, once their workspace is shown, so one a request comes from
    /// is taken up first, as [`Self::adopt_core_terminal`] does for this
    /// computer: an agent asks from the background too. Nothing on screen
    /// changes.
    pub(crate) fn new_work_requests(&mut self, cx: &App) -> Vec<LabelRequests> {
        let Some(store) = cx.try_global::<Store>() else {
            return Vec::new();
        };
        for (scope, terminal) in self.core_terminals.undriven_requests() {
            let found = store.in_scope(&scope).find_map(|tab| {
                let mut restored = driving(tab)?;
                if !restored.panes.contains(&terminal) {
                    return None;
                }
                restored.saved = tab.location.clone();
                restored.workspace = Some((tab.scope.clone(), tab.workspace_id.clone()));
                Some((tab.id, restored))
            });
            if let Some((tab, restored)) = found {
                self.core_terminals.tabs.entry(tab).or_insert(restored);
            }
        }
        self.core_terminals
            .work_label_requests(|scope| store.in_scope(scope).any(|tab| driving(tab).is_some()))
    }
}

#[cfg(test)]
mod tests;
