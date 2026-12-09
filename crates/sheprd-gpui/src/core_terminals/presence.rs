//! The core side of where the person is (`remote_browser::presence`): the
//! labels a window writes on other hosts' terminals it shows while the
//! person uses it, what this computer's own core carries from windows
//! elsewhere, and requests forwarded to them as labels.

use super::{CoreTerminals, Host};
use crate::browser::{Scope, TabId};
use crate::remote_browser::presence;
use sheprd_backend::TerminalId;
use sheprd_core_client::CoreBackend;
use std::{collections::BTreeMap, time::Instant};

impl CoreTerminals {
    /// Notes changes to presence labels on this computer's core's
    /// terminals, as of the core's latest listing.
    pub(crate) fn observe_viewers(&mut self) {
        let Some(now) = self.infos.core_read_at() else {
            return;
        };
        let listed = self
            .infos
            .core_terminals()
            .map(|info| (info.id.as_str(), &info.labels));
        self.viewers.observe(listed, now);
    }

    /// When a window elsewhere was last seen used on `terminal` of this
    /// computer's core.
    pub(crate) fn viewer_seen(&self, terminal: &str) -> Option<Instant> {
        self.viewers.latest(terminal)
    }

    /// The labels of `terminal` on this computer's core, when it lists it.
    pub(crate) fn local_labels(&self, terminal: &str) -> Option<&BTreeMap<String, String>> {
        self.infos
            .core_terminals()
            .find(|info| info.id.as_str() == terminal)
            .map(|info| &info.labels)
    }

    /// Other hosts' terminals in the tabs `shown` keeps, which this window
    /// drives, at most [`presence::MAX_LABELLED`].
    pub(crate) fn presence_targets(
        &self,
        shown: impl Fn(TabId) -> bool,
    ) -> Vec<(Scope, TerminalId)> {
        let mut targets: Vec<(Scope, TerminalId)> = self
            .tabs
            .iter()
            .filter(|(id, tab)| !tab.observe && shown(**id))
            .filter_map(|(_, tab)| match &tab.host {
                Host::Remote(scope) => Some((scope, tab)),
                Host::Local => None,
            })
            .flat_map(|(scope, tab)| {
                tab.panes
                    .terminals()
                    .into_iter()
                    .filter(|terminal| !terminal.is_tmux())
                    .map(move |terminal| (scope.clone(), terminal.clone()))
            })
            .collect();
        targets.sort_by(|(a_scope, a), (b_scope, b)| {
            a_scope
                .as_str()
                .cmp(b_scope.as_str())
                .then_with(|| a.cmp(b))
        });
        targets.dedup();
        targets.truncate(presence::MAX_LABELLED);
        targets
    }

    /// Sets `name` to `value` on `targets`, on a thread of its own.
    pub(crate) fn announce(&self, targets: Vec<(Scope, TerminalId)>, name: String, value: String) {
        let writes: Vec<(CoreBackend, TerminalId)> = targets
            .into_iter()
            .filter_map(|(scope, terminal)| {
                let backend = self.backend_of(&Host::Remote(scope))?;
                (!backend.core().is_lost()).then(|| (backend.clone(), terminal))
            })
            .collect();
        if writes.is_empty() {
            return;
        }
        let spawned = std::thread::Builder::new()
            .name("herdr-core-presence".into())
            .spawn(move || {
                let labels = BTreeMap::from([(name.as_str(), value.as_str())]);
                for (backend, terminal) in writes {
                    if let Err(error) = backend.core().label(terminal.as_str(), &labels) {
                        tracing::debug!(%error, "Could not label a terminal as viewed");
                    }
                }
            });
        if let Err(error) = spawned {
            tracing::warn!(%error, "Could not start a herdr-core presence worker");
        }
    }

    /// The connection to this computer's core, for a worker that forwards
    /// a request to windows elsewhere.
    pub(crate) fn local_backend(&self) -> Option<CoreBackend> {
        self.backend_of(&Host::Local)
            .filter(|backend| !backend.core().is_lost())
            .cloned()
    }
}
