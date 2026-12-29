//! Whether a worktree may move to another host by itself, and to which one.
//!
//! [`decide`] is pure: the settings the person chose, the hosts Smart
//! Dispatch ranks, and the automatic moves made before go in, and a host or
//! the reason to stay comes out. Anything unknown means staying.
//!
//! An agent asks for a move with `sheprd teleport --to auto --when-idle
//! --yes`. [`queue`] holds it until the worktree is idle, [`drive`] decides
//! and starts it from a window's tick, [`consent`] has the person's answer
//! for a host nobody asked them about yet, and [`mover`] carries it out. After a
//! quit or a crash [`late`] tells the chats [`ledger`] still lists.
// i18n: migrated

mod ask;
mod consent;
mod drive;
mod history;
mod late;
mod ledger;
mod mover;
mod notice;
mod queue;
mod reason;
mod text;

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;

pub(crate) use ask::{Deciding, cancel, status};
pub(crate) use history::{History, Move, Worktree};
pub(crate) use ledger::Ledger;
pub(crate) use queue::{Full, Subject, Terms, landed, moving};
pub(crate) use reason::Reason;
#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
pub(crate) use tests::hosts_that_print;

use crate::{
    config::TeleportConfig,
    dispatch::{Candidate, Load, Ranked},
};
use std::time::Duration;

/// A source with at least this share of its cores idle is not busy: the
/// work has room where it is, so moving it would only interrupt it.
const IDLE_SHARE: f32 = 0.25;
/// How many more cores of room the target needs than the source: enough for
/// one agent's build, so work never moves for a small or passing difference.
const MARGIN_CORES: f32 = 2.;
/// A worktree rests this long after a move: a move costs minutes and cold
/// build caches, which an hour of work there pays back.
const COOLDOWN: Duration = Duration::from_secs(60 * 60);
/// The span "today" covers: a rolling day, so midnight resets nothing.
const DAY: Duration = Duration::from_secs(24 * 60 * 60);
/// Automatic moves of one worktree in a [`DAY`]: past three, the hosts are
/// all busy in turn and moving again would not help.
const DAILY_MOVES: usize = 3;
/// How long a move may take to show in its target's load: the 5 minute load
/// average has caught up after twice its span.
const ARRIVAL_WINDOW: Duration = Duration::from_secs(10 * 60);
/// Automatic moves one host takes in an [`ARRIVAL_WINDOW`], so agents that
/// decide at once do not all pick the same idle machine.
const MAX_ARRIVALS: usize = 2;

/// What a decision is made from.
pub(crate) struct Request<'a> {
    pub settings: &'a TeleportConfig,
    /// Every host, best first, the worktree's own included, as
    /// `SheprdWindow::rank_hosts` returns them: without the load of a host
    /// whose latest sample failed, and with why Teleport cannot use one.
    pub hosts: &'a [Ranked],
    /// The endpoint the worktree is on.
    pub source: &'a str,
    pub worktree: &'a Worktree,
    /// [`History::moves`]: `None` when it cannot be relied on.
    pub history: Option<&'a [Move]>,
    /// Seconds since the Unix epoch.
    pub now: u64,
}

/// Why a worktree stays where it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Stay {
    /// The person turned automatic moves off.
    Off,
    /// This host has room, and the person has not said yet whether work may
    /// move there by itself. No host they allowed can take it.
    NotAnswered { endpoint_id: String, host: String },
    /// Earlier moves are unknown, or this one cannot be saved, so no limit
    /// could be kept.
    HistoryUnavailable,
    /// The repository, branch or a host has no name the limits can be kept
    /// by. The record itself is fine.
    Unnamed,
    /// A move of it began less than [`COOLDOWN`] ago, wherever it ended.
    Cooldown { minutes_left: u64 },
    /// [`DAILY_MOVES`] moves of it began within a [`DAY`].
    DailyLimit { moves: usize },
    /// The host it is on has no load sample.
    SourceUnknown,
    /// The host it is on has room.
    SourceNotBusy,
    /// No host can take it, other than its own and those the person refused.
    NoAllowedHost,
    /// Such hosts are connected, but none has a load sample.
    TargetUnknown,
    /// None of them has [`MARGIN_CORES`] more room.
    NoClearGain,
    /// A move of it from or to the host with room began within a [`DAY`].
    WouldReturn { host: String },
    /// The host with room took [`MAX_ARRIVALS`] moves just now.
    HostTaken { host: String },
}

/// The host to move to, or why to stay. Record the move in the same turn of
/// the UI thread as the decision, so the next decision counts it, and start
/// it once [`History::saved`] says so.
pub(crate) fn decide<'a>(request: &Request<'a>) -> Result<&'a Ranked, Stay> {
    let settings = request.settings;
    if !settings.auto_moves {
        return Err(Stay::Off);
    }
    let history = request.history.ok_or(Stay::HistoryUnavailable)?;
    // A move from the future, after the clock was set back, counts as new.
    let age = |made: &Move| Duration::from_secs(request.now.saturating_sub(made.at));
    let today: Vec<&Move> = history
        .iter()
        .filter(|made| age(made) < DAY && made.worktree.same(request.worktree))
        .collect();
    if let Some(latest) = today.iter().map(|made| age(made)).min()
        && latest < COOLDOWN
    {
        return Err(Stay::Cooldown {
            minutes_left: (COOLDOWN - latest).as_secs().div_ceil(60),
        });
    }
    if today.len() >= DAILY_MOVES {
        return Err(Stay::DailyLimit { moves: today.len() });
    }

    // An endpoint is the host a move names when it is the same machine too:
    // the limits are about the machine, however often it is listed.
    let machine = |id: &str, kept: &Option<String>| {
        kept.clone().or_else(|| {
            let named = request.hosts.iter();
            named
                .filter(|host| host.candidate.endpoint_id == id)
                .find_map(|host| host.machine.clone())
        })
    };
    let names = |id: &str, kept: &Option<String>, host: &Ranked| {
        host.candidate.endpoint_id == id
            || (host.machine.is_some() && machine(id, kept) == host.machine)
    };

    let source = request
        .hosts
        .iter()
        .map(|host| &host.candidate)
        .find(|candidate| candidate.endpoint_id == request.source)
        .ok_or(Stay::SourceUnknown)?;
    if idle_share(source).ok_or(Stay::SourceUnknown)? >= IDLE_SHARE {
        return Err(Stay::SourceNotBusy);
    }
    // Work queued on the source is no room on the target, so an overloaded
    // source counts as full, not as less than full.
    let source_room = room(source).ok_or(Stay::SourceUnknown)?.max(0.);

    let mut stay = Stay::NoAllowedHost;
    let mut blocked = None;
    let mut unanswered = None;
    // Best first, so the first host that passes every rule is the answer,
    // and the first one a limit holds back is the one to explain.
    for host in request.hosts {
        let target = &host.candidate;
        if host.block.is_some()
            || !target.online
            || target.endpoint_id == request.source
            || settings.refuses(&target.endpoint_id)
        {
            continue;
        }
        let Some(target_room) = idle_share(target).and_then(|_| room(target)) else {
            if stay == Stay::NoAllowedHost {
                stay = Stay::TargetUnknown;
            }
            continue;
        };
        if target_room - source_room < MARGIN_CORES {
            stay = Stay::NoClearGain;
            continue;
        }
        // Sent there and no longer there means someone took it back.
        if today.iter().any(|made| {
            names(&made.from, &made.from_machine, host) || names(&made.to, &made.to_machine, host)
        }) {
            blocked.get_or_insert_with(|| Stay::WouldReturn {
                host: target.label.clone(),
            });
            continue;
        }
        let arrivals = history
            .iter()
            .filter(|made| age(made) < ARRIVAL_WINDOW && names(&made.to, &made.to_machine, host))
            .count();
        if arrivals >= MAX_ARRIVALS {
            blocked.get_or_insert_with(|| Stay::HostTaken {
                host: target.label.clone(),
            });
            continue;
        }
        if settings.allows(&target.endpoint_id) {
            return Ok(host);
        }
        unanswered.get_or_insert_with(|| Stay::NotAnswered {
            endpoint_id: target.endpoint_id.clone(),
            host: target.label.clone(),
        });
    }
    Err(unanswered.or(blocked).unwrap_or(stay))
}

/// The share of a host's cores with nothing to run, or `None` without a
/// sample that says.
fn idle_share(candidate: &Candidate) -> Option<f32> {
    let load = candidate.load.filter(|_| candidate.online)?;
    let Load {
        cores, load5, cpu, ..
    } = load;
    let cores = cores.filter(|&cores| cores > 0)?;
    // `spare_cores` clamps, which would read a broken number as a load.
    if [load5, cpu]
        .into_iter()
        .flatten()
        .any(|busy| !busy.is_finite() || busy < 0.)
    {
        return None;
    }
    Some(load.spare_cores()? / cores as f32)
}

/// The host's Smart Dispatch score without what leans it towards the host
/// on screen or the person's habits: neither is room to work in.
fn room(candidate: &Candidate) -> Option<f32> {
    Candidate {
        current: false,
        picks: 0,
        ..candidate.clone()
    }
    .score()
}
