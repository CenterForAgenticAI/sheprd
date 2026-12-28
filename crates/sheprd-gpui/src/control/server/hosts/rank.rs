//! `host rank`: every host as a place for the caller's worktree, best first.
//! Load is sampled only while something shows it, so a request has every
//! host sampled for a moment and waits, a bounded time, for the answers.
use super::{Watches, socket, window_for};
use crate::{
    SheprdWindow,
    control::protocol::{
        Caller, ErrorCode, Response,
        hosts::{HostRank, RANK_WAIT_SECONDS, RankedHost, Reply},
    },
    dispatch::{Load, Origin, Ranked, Sampling},
};
use gpui::App;
use std::time::{Duration, Instant};

pub(super) fn run(caller: Caller, incoming: socket::Incoming, watches: &mut Watches, cx: &mut App) {
    let handle = match window_for(&caller, cx) {
        Ok(handle) => handle,
        Err(response) => return incoming.respond(response),
    };
    let mut sampling = None;
    watches.add(
        incoming,
        Duration::from_secs(RANK_WAIT_SECONDS),
        move |cx| {
            handle
                .update(cx, |view, _, cx| {
                    answer(view, &caller, &mut sampling, Instant::now(), cx)
                })
                .unwrap_or_else(|_| Some(Response::error(ErrorCode::NoWindow, "The window closed")))
        },
        Response::error(
            ErrorCode::Timeout,
            "The hosts' load was not read in time; try again",
        ),
        cx,
    );
}

/// The ranking, once the hosts have been sampled or had their time.
pub(super) fn answer(
    view: &mut SheprdWindow,
    caller: &Caller,
    sampling: &mut Option<Sampling>,
    now: Instant,
    cx: &App,
) -> Option<Response> {
    // A caller in no workspace is refused before any host is asked.
    let found = match super::super::work::find(view, caller) {
        Ok(found) => found,
        Err(response) => return Some(response),
    };
    let endpoint = &view.endpoints[found.index];
    let origin = Origin::of(&endpoint.id, &found.workspace);
    let host = endpoint.label.clone();
    let branch = found.workspace.branch;
    let sampling = *sampling.get_or_insert_with(|| view.request_host_loads(now));
    if !view.host_loads_ready(sampling, now) {
        return None;
    }
    let Some(hosts) = view.rank_hosts(&origin, sampling, cx) else {
        return Some(super::super::not_found("The caller's host is gone"));
    };
    Some(Response::Host {
        reply: Reply::Rank(Box::new(HostRank {
            host,
            repository: origin.repository,
            branch,
            hosts: hosts.into_iter().map(info).collect(),
        })),
    })
}

fn info(host: Ranked) -> RankedHost {
    let (sampled, score) = (host.sampled(), host.score());
    let Ranked {
        candidate,
        paused,
        load_error,
        block,
        machine: _,
    } = host;
    // An offline host's last sample says nothing about it now.
    let load = candidate.load.filter(|_| sampled).unwrap_or_default();
    RankedHost {
        id: candidate.endpoint_id,
        label: candidate.label,
        own: candidate.current,
        online: candidate.online,
        paused,
        sampled,
        sample_error: load_error,
        score,
        spare_cores: Load::spare_cores(load),
        cpu_percent: load.cpu,
        cores: load.cores,
        load5: load.load5,
        memory_percent: load.memory,
        working_agents: candidate.working,
        repository: candidate.repository,
        teleport: block.is_none(),
        teleport_block: block,
    }
}
