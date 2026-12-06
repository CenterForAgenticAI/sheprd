//! `[chat] auto_rename_spaces`: automatically renames an unnamed space in the
//! background once its attached agent chats reach [`AUTO_RENAME_ROUND_TRIPS`]
//! completed round trips.
//!
//! Naming runs through [`super::work::ask_claude_for_space`] (a standalone
//! background Claude process reading a bounded excerpt of the space's chat
//! transcripts with the customizable `space-name.md` prompt). Nothing is ever
//! sent to the user's ACP agent.
//!
//! Spaces that already have a custom name, spaces that already had 3 or more
//! round trips when first observed, and spaces already attempted once are left
//! alone. One background rename runs at a time; turning the setting off or
//! closing the window cancels any in-flight work.

use super::{Error, next_request, work};
use crate::{
    SheprdWindow,
    browser::{Scope, Store},
    chat::Surface,
    core_terminals::Host,
};
use gpui::{App, Context};
use sheprd_chat_protocol::{
    excerpt,
    naming::{AUTO_RENAME_ROUND_TRIPS, completed_round_trips},
};
use sheprd_client::Method;
use std::{
    collections::{HashMap, HashSet},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

/// Maximum chats read for a space's background naming excerpt.
const MAX_CHATS: usize = 4;

/// A space that automatic renaming tracks.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(super) enum SpaceKey {
    /// A Herdr 1 workspace on a specific daemon boot.
    Herdr {
        endpoint_id: String,
        boot_id: String,
        workspace_id: String,
    },
    /// A workspace the app keeps for Herdr 2 / tmux terminals.
    Kept { scope: Scope, workspace_id: String },
}

/// One background rename currently running. Dropping it stops its worker.
#[derive(Debug)]
struct InFlight {
    request: u64,
    cancelled: Arc<AtomicBool>,
}

impl Drop for InFlight {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
    }
}

#[cfg(test)]
pub(crate) type Runner =
    Arc<dyn Fn(Vec<(String, String)>, Arc<AtomicBool>) -> Result<String, Error> + Send + Sync>;

/// Per-window tracker for automatic space renaming.
#[derive(Default)]
pub(crate) struct AutoRename {
    /// Spaces already seen with an attached chat while the setting was on.
    seen: HashSet<SpaceKey>,
    /// Spaces done with: already named, past the threshold on first sight, or
    /// already attempted once.
    settled: HashSet<SpaceKey>,
    /// The single background rename currently running, if any.
    in_flight: Option<InFlight>,
    #[cfg(test)]
    runner: Option<Runner>,
}

impl AutoRename {
    /// Stops any in-flight job and clears history so re-enabling starts fresh.
    pub(crate) fn reset(&mut self) {
        self.in_flight = None;
        self.seen.clear();
        self.settled.clear();
    }

    #[cfg(test)]
    pub(crate) fn set_runner_for_test(&mut self, runner: Runner) {
        self.runner = Some(runner);
    }

    #[cfg(test)]
    pub(crate) fn is_running(&self) -> bool {
        self.in_flight.is_some()
    }
}

/// Summary of attached chats inside one space on the current tick.
struct SpaceChats {
    unnamed: bool,
    round_trips: usize,
    excerpts: Vec<(String, String)>,
}

impl SheprdWindow {
    /// Runs every tick after [`Self::poll_chats`]: tracks round trips in
    /// unnamed spaces and kicks off a background space rename once one reaches
    /// [`AUTO_RENAME_ROUND_TRIPS`].
    pub(crate) fn poll_auto_rename_spaces(&mut self, cx: &mut Context<Self>) {
        if !self.config.features.acp_chats || !self.config.chat.auto_rename_spaces {
            self.auto_rename.reset();
            return;
        }
        self.prune_auto_rename(cx);
        let mut order: Vec<SpaceKey> = Vec::new();
        let mut by_space: HashMap<SpaceKey, SpaceChats> = HashMap::new();
        for pane in self.chats.panes() {
            if !pane.attached() {
                continue;
            }
            let Some((key, unnamed)) = self.auto_rename_space_of(&pane.target, cx) else {
                continue;
            };
            let transcript = pane.session.transcript();
            let trips = completed_round_trips(transcript);
            let entry = by_space.entry(key.clone()).or_insert_with(|| {
                order.push(key);
                SpaceChats {
                    unnamed,
                    round_trips: 0,
                    excerpts: Vec::new(),
                }
            });
            entry.unnamed &= unnamed;
            entry.round_trips = entry.round_trips.saturating_add(trips);
            if entry.excerpts.len() < MAX_CHATS {
                let text = excerpt::transcript(transcript);
                if !text.is_empty() {
                    entry.excerpts.push((transcript.agent.clone(), text));
                }
            }
        }
        let mut due: Option<(SpaceKey, work::Reading)> = None;
        for key in order {
            let Some(chats) = by_space.remove(&key) else {
                continue;
            };
            if !chats.unnamed {
                self.auto_rename.seen.insert(key.clone());
                self.auto_rename.settled.insert(key);
                continue;
            }
            let first_sight = self.auto_rename.seen.insert(key.clone());
            if first_sight && chats.round_trips >= AUTO_RENAME_ROUND_TRIPS {
                // Pre-existing conversation already past 3 round trips: leave it alone.
                self.auto_rename.settled.insert(key);
                continue;
            }
            if self.auto_rename.settled.contains(&key)
                || self.auto_rename.in_flight.is_some()
                || chats.round_trips < AUTO_RENAME_ROUND_TRIPS
                || chats.excerpts.is_empty()
            {
                continue;
            }
            if due.is_none() {
                due = Some((
                    key,
                    work::Reading {
                        chats: chats.excerpts,
                        terminals: Vec::new(),
                    },
                ));
            }
        }
        if let Some((key, reading)) = due {
            self.start_auto_rename(key, reading, cx);
        }
    }

    fn prune_auto_rename(&mut self, cx: &App) {
        let selected = self
            .endpoints
            .get(self.selected_endpoint)
            .zip(self.live.snapshot.as_deref())
            .filter(|_| self.live.status.is_connected());
        let store = cx.try_global::<Store>();
        let keep = |key: &SpaceKey| match key {
            SpaceKey::Herdr {
                endpoint_id,
                boot_id,
                workspace_id,
            } => match selected {
                Some((endpoint, snapshot)) if endpoint.id == *endpoint_id => {
                    snapshot.boot_id == *boot_id
                        && snapshot
                            .workspaces
                            .iter()
                            .any(|w| w.workspace_id == *workspace_id)
                }
                _ => true,
            },
            SpaceKey::Kept {
                scope,
                workspace_id,
            } => store.is_some_and(|store| store.kept_workspace(scope, workspace_id).is_some()),
        };
        self.auto_rename.seen.retain(&keep);
        self.auto_rename.settled.retain(&keep);
    }

    /// Resolves `target` to the space it belongs to and whether that space is
    /// still unnamed (neither manually named nor already auto-renamed).
    fn auto_rename_space_of(
        &self,
        target: &crate::chat::Target,
        cx: &App,
    ) -> Option<(SpaceKey, bool)> {
        match &target.surface {
            Surface::Herdr => {
                if !self.live.status.is_connected() {
                    return None;
                }
                let snapshot = self.live.snapshot.as_deref()?;
                let endpoint = self.endpoints.get(self.selected_endpoint)?;
                let pane = snapshot
                    .panes
                    .iter()
                    .find(|pane| pane.pane_id == target.pane_id)?;
                let workspace = snapshot
                    .workspaces
                    .iter()
                    .find(|workspace| workspace.workspace_id == pane.workspace_id)?;
                Some((
                    SpaceKey::Herdr {
                        endpoint_id: endpoint.id.clone(),
                        boot_id: snapshot.boot_id.clone(),
                        workspace_id: workspace.workspace_id.clone(),
                    },
                    !workspace.custom_label,
                ))
            }
            Surface::Core(terminal) => self.core_auto_rename_space(&Host::Local, terminal, cx),
            Surface::RemoteCore { host, terminal } => {
                self.core_auto_rename_space(host, terminal, cx)
            }
        }
    }

    fn core_auto_rename_space(
        &self,
        host: &Host,
        terminal: &sheprd_backend::TerminalId,
        cx: &App,
    ) -> Option<(SpaceKey, bool)> {
        let tab_id = self.core_terminals.tab_of_on(host, terminal)?;
        let store = cx.try_global::<Store>()?;
        let tab = store.get(tab_id)?;
        if let Some(kept) = store.kept_workspace(&tab.scope, &tab.workspace_id) {
            if crate::browser::is_herdr_app(&kept.id) {
                return None;
            }
            return Some((
                SpaceKey::Kept {
                    scope: tab.scope.clone(),
                    workspace_id: kept.id.clone(),
                },
                !kept.custom,
            ));
        }
        // Core tab sitting inside a Herdr 1 workspace on the selected host.
        if !self.live.status.is_connected() {
            return None;
        }
        let endpoint = self.endpoints.get(self.selected_endpoint)?;
        if crate::browser::scope(endpoint) != tab.scope {
            return None;
        }
        let snapshot = self.live.snapshot.as_deref()?;
        let workspace = snapshot
            .workspaces
            .iter()
            .find(|workspace| workspace.workspace_id == tab.workspace_id)?;
        Some((
            SpaceKey::Herdr {
                endpoint_id: endpoint.id.clone(),
                boot_id: snapshot.boot_id.clone(),
                workspace_id: workspace.workspace_id.clone(),
            },
            !workspace.custom_label,
        ))
    }

    fn start_auto_rename(&mut self, key: SpaceKey, reading: work::Reading, cx: &mut Context<Self>) {
        let request = next_request();
        let cancelled = Arc::new(AtomicBool::new(false));
        self.auto_rename.settled.insert(key.clone());
        self.auto_rename.in_flight = Some(InFlight {
            request,
            cancelled: cancelled.clone(),
        });
        #[cfg(test)]
        let runner = self.auto_rename.runner.clone();
        let work = cx.background_executor().spawn(async move {
            #[cfg(test)]
            if let Some(runner) = runner {
                return runner(reading.chats, cancelled);
            }
            work::ask_claude_for_space(reading, &cancelled)
        });
        cx.spawn(async move |this, cx| {
            let answer = work.await;
            let _ = this.update(cx, |this, cx| {
                this.finish_auto_rename(request, key, answer, cx);
            });
        })
        .detach();
    }

    fn finish_auto_rename(
        &mut self,
        request: u64,
        key: SpaceKey,
        answer: Result<String, Error>,
        cx: &mut Context<Self>,
    ) {
        let current = self
            .auto_rename
            .in_flight
            .as_ref()
            .is_some_and(|job| job.request == request);
        if !current {
            return;
        }
        self.auto_rename.in_flight = None;
        if !self.config.features.acp_chats || !self.config.chat.auto_rename_spaces {
            return;
        }
        let name = match answer {
            Ok(name) => name,
            Err(error) => {
                tracing::info!(%error, "Automatic space rename skipped");
                return;
            }
        };
        let label = name.trim();
        if label.is_empty() {
            return;
        }
        match key {
            SpaceKey::Kept {
                scope,
                workspace_id,
            } => {
                let unnamed = cx.try_global::<Store>().is_some_and(|store| {
                    store
                        .kept_workspace(&scope, &workspace_id)
                        .is_some_and(|w| !w.custom && !crate::browser::is_herdr_app(&w.id))
                });
                if !unnamed {
                    return;
                }
                if Store::update(cx, |store| store.rename_kept(&scope, &workspace_id, label)) {
                    self.refresh_core_session(cx);
                    cx.notify();
                }
            }
            SpaceKey::Herdr {
                endpoint_id,
                boot_id,
                workspace_id,
            } => {
                let Some(index) = self
                    .endpoints
                    .iter()
                    .position(|endpoint| endpoint.id == endpoint_id)
                else {
                    return;
                };
                let live = if index == self.selected_endpoint {
                    &self.live
                } else {
                    &self.endpoints[index].live
                };
                if !live.status.is_connected() {
                    return;
                }
                let unnamed = live.snapshot.as_deref().is_some_and(|snapshot| {
                    snapshot.boot_id == boot_id
                        && snapshot
                            .workspaces
                            .iter()
                            .any(|w| w.workspace_id == workspace_id && !w.custom_label)
                });
                if !unnamed {
                    return;
                }
                let Some(handle) = self.endpoints[index].connection.handle.as_ref() else {
                    return;
                };
                let params = serde_json::json!({
                    "workspace_id": workspace_id,
                    "label": label,
                });
                if let Err(error) = handle.request(&boot_id, Method::WorkspaceRename, params) {
                    tracing::info!(%error, "Automatic space rename request failed");
                }
            }
        }
    }
}
