//! Choosing which backend (`herdr`, `herdr-core`, or `tmux`) a new Sheprd
//! space runs on: the one the user used last when the host can run it, else
//! the one with the most open spaces, else the configured terminal backend.
use crate::{SheprdWindow, browser::scope, core_terminals::Host};
use gpui::App;
use sheprd_backend::TerminalBackend;
use sheprd_session::Keeper;

const ORDER: [TerminalBackend; 3] = [
    TerminalBackend::Core,
    TerminalBackend::Herdr,
    TerminalBackend::Tmux,
];

/// Open space counts on a host (or across the window's hosts), one per
/// terminal backend.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Counts {
    pub(crate) herdr: usize,
    pub(crate) core: usize,
    pub(crate) tmux: usize,
}

impl Counts {
    pub(crate) fn get(self, backend: TerminalBackend) -> usize {
        match backend {
            TerminalBackend::Herdr => self.herdr,
            TerminalBackend::Core => self.core,
            TerminalBackend::Tmux => self.tmux,
        }
    }

    pub(crate) fn add(&mut self, backend: TerminalBackend, count: usize) {
        match backend {
            TerminalBackend::Herdr => self.herdr += count,
            TerminalBackend::Core => self.core += count,
            TerminalBackend::Tmux => self.tmux += count,
        }
    }

    pub(crate) fn is_empty(self) -> bool {
        self.herdr == 0 && self.core == 0 && self.tmux == 0
    }
}

/// Which terminal backends a host can create a space on right now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Availability {
    pub(crate) herdr: bool,
    pub(crate) core: bool,
    pub(crate) tmux: bool,
}

impl Availability {
    pub(crate) fn supports(self, backend: TerminalBackend) -> bool {
        match backend {
            TerminalBackend::Herdr => self.herdr,
            TerminalBackend::Core => self.core,
            TerminalBackend::Tmux => self.tmux,
        }
    }
}

/// The available backend with the most open spaces, breaking ties by the
/// caller's workspace backend, then the configured terminal backend, then
/// `ORDER`. Returns `None` when no available backend has any open space.
pub(crate) fn most_used(
    counts: Counts,
    caller: Option<TerminalBackend>,
    configured: TerminalBackend,
    available: Availability,
) -> Option<TerminalBackend> {
    let best = ORDER
        .into_iter()
        .filter(|&backend| available.supports(backend))
        .map(|backend| counts.get(backend))
        .max()
        .unwrap_or(0);
    if best == 0 {
        return None;
    }
    let tied =
        |backend: TerminalBackend| available.supports(backend) && counts.get(backend) == best;
    if let Some(caller) = caller.filter(|&backend| tied(backend)) {
        return Some(caller);
    }
    if tied(configured) {
        return Some(configured);
    }
    ORDER.into_iter().find(|&backend| tied(backend))
}

/// Picks the backend for a new space:
/// 1. `explicit`, if requested (returning `None` if unavailable on the host).
/// 2. `last` (what the user last used), if available.
/// 3. The available backend with the most open spaces (`counts`).
/// 4. `configured` (Settings > Terminal backend), then `caller`, then `ORDER`.
pub(crate) fn pick(
    explicit: Option<TerminalBackend>,
    last: Option<TerminalBackend>,
    counts: Counts,
    caller: Option<TerminalBackend>,
    configured: TerminalBackend,
    available: Availability,
) -> Option<TerminalBackend> {
    if let Some(backend) = explicit {
        return available.supports(backend).then_some(backend);
    }
    if let Some(last) = last.filter(|&backend| available.supports(backend)) {
        return Some(last);
    }
    if let Some(most) = most_used(counts, caller, configured, available) {
        return Some(most);
    }
    if available.supports(configured) {
        return Some(configured);
    }
    if let Some(caller) = caller.filter(|&backend| available.supports(backend)) {
        return Some(caller);
    }
    ORDER
        .into_iter()
        .find(|&backend| available.supports(backend))
}

impl SheprdWindow {
    /// Which backends host `index` can create a space on right now.
    pub(crate) fn space_backend_availability(&self, index: usize) -> Availability {
        let Some(endpoint) = self.endpoints.get(index) else {
            return Availability {
                herdr: false,
                core: false,
                tmux: false,
            };
        };
        let live = self.live_at(index);
        let herdr = !live.herdr_1_unavailable()
            && live.status.is_connected()
            && live.snapshot.is_some()
            && endpoint.connection.handle.is_some()
            && (endpoint.connection.target.is_remote() || live.local_daemon_peer);
        let scope = scope(endpoint);
        let host = Host::of(&scope);
        let host_enabled = matches!(host, Host::Local) || self.saved_target(&scope).is_some();
        let core = host_enabled && !self.core_terminals.lacks_core(&host);
        let tmux = cfg!(feature = "tmux") && host_enabled;
        Availability { herdr, core, tmux }
    }

    /// Open spaces by backend on host `index`, falling back to every enabled
    /// host in the window when `index` has no open spaces yet.
    pub(crate) fn space_backend_counts(&self, index: usize, cx: &App) -> Counts {
        let mut counts = self.host_space_counts(index, cx);
        if counts.is_empty() {
            for (other, endpoint) in self.endpoints.iter().enumerate() {
                if other != index && endpoint.enabled {
                    let more = self.host_space_counts(other, cx);
                    counts.herdr += more.herdr;
                    counts.core += more.core;
                    counts.tmux += more.tmux;
                }
            }
        }
        counts
    }

    fn host_space_counts(&self, index: usize, cx: &App) -> Counts {
        let Some(endpoint) = self.endpoints.get(index) else {
            return Counts::default();
        };
        let scope = scope(endpoint);
        let sessions = self.sessions(index);
        let mut counts = Counts::default();
        if let Some(herdr) = &sessions.herdr_1 {
            counts.herdr += herdr.workspaces.len();
        }
        if let Some(core) = &sessions.core {
            for workspace in &core.workspaces {
                let (core_panes, tmux_panes) =
                    self.kept_workspace_terminal_counts(index, &workspace.id, cx);
                match core_panes.cmp(&tmux_panes) {
                    std::cmp::Ordering::Greater => counts.core += 1,
                    std::cmp::Ordering::Less => counts.tmux += 1,
                    std::cmp::Ordering::Equal if core_panes == 0 => {
                        if let Some(pending) = self.pending_workspace_backend(&scope, &workspace.id)
                        {
                            counts.add(pending, 1);
                        }
                    }
                    std::cmp::Ordering::Equal => {}
                }
            }
        }
        counts
    }

    /// Chooses the backend for a new space on host `index`.
    pub(crate) fn space_backend_for(
        &self,
        index: usize,
        explicit: Option<TerminalBackend>,
        caller_workspace: Option<(Keeper, &str)>,
        cx: &App,
    ) -> Option<TerminalBackend> {
        let available = self.space_backend_availability(index);
        let last = crate::worktree_landing::Remembered::space_backend(cx);
        let counts = self.space_backend_counts(index, cx);
        let caller = caller_workspace
            .and_then(|(keeper, id)| self.workspace_single_backend(index, keeper, id, cx));
        pick(
            explicit,
            last,
            counts,
            caller,
            self.config.terminal_backend,
            available,
        )
    }

    /// Records `backend` as the terminal backend last used to create a space
    /// or terminal.
    pub(crate) fn record_space_backend(&self, backend: TerminalBackend, cx: &mut App) {
        crate::worktree_landing::Remembered::record_space_backend(backend, cx);
    }

    /// Records the backend a newly created kept space uses (`tmux` when
    /// configured, otherwise `herdr-core`).
    pub(crate) fn record_kept_space_backend(&self, cx: &mut App) {
        let backend = if self.config.terminal_backend == TerminalBackend::Tmux {
            TerminalBackend::Tmux
        } else {
            TerminalBackend::Core
        };
        self.record_space_backend(backend, cx);
    }

    /// The most-used backend on host `index` among `available`, if any open
    /// space uses one.
    pub(crate) fn most_used_space_backend(
        &self,
        index: usize,
        caller: Option<TerminalBackend>,
        available: Availability,
        cx: &App,
    ) -> Option<TerminalBackend> {
        let counts = self.space_backend_counts(index, cx);
        most_used(counts, caller, self.config.terminal_backend, available)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
