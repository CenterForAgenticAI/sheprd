//! Ranking every host for work that is already in a checkout: where the
//! worktree of a command's caller could move to. It scores as the pickers
//! do, but measures from the host the work is on, shown or not, and lists
//! the hosts that cannot take it too, saying why.

use super::{Candidate, History, Load, Repository, rank};
use crate::{
    SheprdWindow,
    control::protocol::hosts::TeleportBlock,
    core_terminals::Host,
    teleport::{self, host_for},
};
use gpui::App;
use std::time::{Duration, Instant};

/// How long hosts are given to answer with their load.
const PATIENCE: Duration = Duration::from_secs(8);
/// How long the window has to start sampling and connecting before what is
/// still missing is taken as not coming.
const SETTLE: Duration = Duration::from_millis(500);
/// Sampling goes on this long after a ranking, so the next one is quick.
const DEMAND: Duration = Duration::from_secs(30);

/// The work a ranking is for, and the host it is on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Origin {
    pub endpoint_id: String,
    /// The repository's label; `None` outside a Git checkout.
    pub repository: Option<String>,
    /// Whether it is a linked worktree, the only checkout Teleport moves.
    pub linked: bool,
}

impl Origin {
    /// `workspace` of the host `endpoint_id`.
    pub(crate) fn of(endpoint_id: &str, workspace: &sheprd_session::Workspace) -> Self {
        let tree = workspace.worktree.as_ref();
        Self {
            endpoint_id: endpoint_id.to_owned(),
            repository: tree.map(|tree| tree.label.clone()),
            linked: tree.is_some_and(|tree| tree.linked),
        }
    }
}

/// One host in a ranking, best first.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Ranked {
    /// `current` is the host the work is on. Its load is absent when the
    /// latest sample failed, whatever an older one said.
    pub candidate: Candidate,
    pub paused: bool,
    /// Why the latest load sample failed.
    pub load_error: Option<String>,
    /// Why Teleport cannot take the work there; `None` when it could.
    pub block: Option<TeleportBlock>,
}

impl Ranked {
    /// Whether the host is online and its room is known.
    pub(crate) fn sampled(&self) -> bool {
        self.candidate.online && self.candidate.load.and_then(Load::spare_cores).is_some()
    }

    /// Smart dispatch's score. `None` for a host not sampled as well as an
    /// offline one: without a sample, no room and all of it look the same.
    pub(crate) fn score(&self) -> Option<f32> {
        self.candidate.score().filter(|_| self.sampled())
    }
}

/// `hosts` best first: by score, then the online hosts whose room is not
/// known, then those offline.
fn order(hosts: Vec<Ranked>) -> Vec<Ranked> {
    let candidates: Vec<Candidate> = hosts.iter().map(|host| host.candidate.clone()).collect();
    let mut place = vec![0; hosts.len()];
    for (position, index) in rank(&candidates).into_iter().enumerate() {
        place[index] = position;
    }
    let mut placed: Vec<(usize, Ranked)> = place.into_iter().zip(hosts).collect();
    placed.sort_by_key(|(place, host)| (!host.candidate.online, !host.sampled(), *place));
    placed.into_iter().map(|(_, host)| host).collect()
}

/// A request to have every host's load sampled, from [`SheprdWindow::request_host_loads`].
#[derive(Debug, Clone, Copy)]
pub(crate) struct Sampling {
    /// Not before this: the window may only now be starting its samplers.
    settled: Instant,
    /// Not after this, whatever is missing.
    until: Instant,
}

impl SheprdWindow {
    /// Starts sampling every host's load, which otherwise happens only while
    /// something shows it. Ask [`Self::host_loads_ready`] on later ticks.
    pub(crate) fn request_host_loads(&mut self, now: Instant) -> Sampling {
        let settled = if self.dispatch_sampling() {
            now
        } else {
            now + SETTLE
        };
        self.system_load.demand(now + DEMAND);
        Sampling {
            settled,
            until: now + PATIENCE,
        }
    }

    /// Whether every host that will answer `sampling` has, or its time is
    /// up. A ranking made then still marks what is not sampled.
    pub(crate) fn host_loads_ready(&self, sampling: Sampling, now: Instant) -> bool {
        now >= sampling.until
            || (now >= sampling.settled
                && !(0..self.endpoints.len()).any(|index| self.sample_pending(index)))
    }

    /// Whether the host at `index` may still answer with its load, or with
    /// the agents its core runs.
    fn sample_pending(&self, index: usize) -> bool {
        let endpoint = &self.endpoints[index];
        if self.host_paused(index) {
            return false;
        }
        let host = Host::of(&crate::browser::scope(endpoint));
        if self.core_terminals.connecting(&host) {
            return true;
        }
        self.endpoint_online(index)
            && crate::usage::Host::load_of(&endpoint.connection.target).is_some_and(|host| {
                let reading = self.system_load.get(&host);
                reading.is_none_or(|reading| reading.error().is_none())
                    && self.host_load(index).and_then(Load::spare_cores).is_none()
            })
    }

    fn host_paused(&self, index: usize) -> bool {
        let endpoint = &self.endpoints[index];
        !endpoint.enabled || endpoint.suspended()
    }

    /// Every host of the window as a place for the work of `origin`, best
    /// first, from the load read so far: call [`Self::request_host_loads`] first.
    /// `None` when the window no longer has the host the work is on.
    pub(crate) fn rank_hosts(&self, origin: &Origin, cx: &App) -> Option<Vec<Ranked>> {
        let source = self
            .endpoints
            .iter()
            .position(|endpoint| endpoint.id == origin.endpoint_id)?;
        let source_block = self.teleport_source_block(source, origin.linked);
        let destinations: Vec<usize> = host_for(&self.endpoints[source].connection.target)
            .map(|host| self.teleport_destinations(source, &host))
            .unwrap_or_default()
            .into_iter()
            .map(|(index, _): (usize, teleport::Host)| index)
            .collect();
        let history = cx.try_global::<History>();
        let hosts = (0..self.endpoints.len())
            .map(|index| {
                let target = &self.endpoints[index].connection.target;
                let paused = self.host_paused(index);
                let mut candidate = self.candidate_at(
                    index,
                    source,
                    origin.repository.as_deref().unwrap_or_default(),
                    history,
                );
                // Teleport brings its own connection, so a host the window
                // reaches in any way counts as online here.
                candidate.online = !paused && (candidate.online || self.endpoint_online(index));
                if origin.repository.is_none() {
                    candidate.repository = Repository::Unknown;
                } else if index == source {
                    candidate.repository = Repository::Present;
                }
                let load_error = crate::usage::Host::load_of(target)
                    .and_then(|host| self.system_load.get(&host)?.error().map(str::to_owned))
                    .filter(|_| candidate.online);
                if load_error.is_some() {
                    candidate.load = None;
                }
                let block = if index == source {
                    Some(TeleportBlock::OwnHost)
                } else if source_block.is_some() {
                    source_block
                } else if paused {
                    Some(TeleportBlock::Paused)
                } else if host_for(target).is_err() {
                    Some(TeleportBlock::NotScriptable)
                } else if !destinations.contains(&index) {
                    Some(TeleportBlock::SameMachine)
                } else if !candidate.online {
                    Some(TeleportBlock::Offline)
                } else {
                    None
                };
                Ranked {
                    candidate,
                    paused,
                    load_error,
                    block,
                }
            })
            .collect();
        Some(order(hosts))
    }
}
