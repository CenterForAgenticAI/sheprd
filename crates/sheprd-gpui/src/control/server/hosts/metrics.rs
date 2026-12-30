//! `metrics`: the agents and load each device's own service recorded. Every
//! connected device not asked within the minute is asked now, and the answer
//! waits, a bounded time, for theirs.
use super::{Watches, socket, window_for};
use crate::{
    SheprdWindow,
    control::protocol::{
        Caller, ErrorCode, Response,
        hosts::{FleetMetrics, METRICS_WAIT_SECONDS, MetricsRange, Reply},
    },
    devices_overview::fleet,
};
use gpui::{App, Context};
use std::time::{Duration, Instant, SystemTime};

/// Devices that have not answered by then are left out, so that the rest
/// still show before the caller gives up.
const PATIENCE: Duration = Duration::from_secs(METRICS_WAIT_SECONDS - 5);

pub(super) fn run(
    caller: Caller,
    range: MetricsRange,
    incoming: socket::Incoming,
    watches: &mut Watches,
    cx: &mut App,
) {
    let handle = match window_for(&caller, cx) {
        Ok(handle) => handle,
        Err(response) => return incoming.respond(response),
    };
    let mut asked = None;
    watches.add(
        incoming,
        Duration::from_secs(METRICS_WAIT_SECONDS),
        move |cx| {
            handle
                .update(cx, |view, _, cx| {
                    answer(view, range, &mut asked, Instant::now(), cx)
                })
                .unwrap_or_else(|_| Some(Response::error(ErrorCode::NoWindow, "The window closed")))
        },
        Response::error(
            ErrorCode::Timeout,
            "The hosts' metrics were not read in time; try again",
        ),
        cx,
    );
}

/// The metrics, once every device answered or had its time.
pub(super) fn answer(
    view: &mut SheprdWindow,
    range: MetricsRange,
    asked: &mut Option<Instant>,
    now: Instant,
    cx: &mut Context<SheprdWindow>,
) -> Option<Response> {
    let since = *asked.get_or_insert_with(|| {
        view.read_fleet_metrics(range, false, cx);
        now
    });
    let fleet = &view.devices_overview.fleet;
    if fleet.reading(range) && now.duration_since(since) < PATIENCE {
        return None;
    }
    let devices = view.overview_devices();
    let last = fleet::step(range, SystemTime::now());
    let totals = fleet.totals(&devices, range, last);
    let step_seconds = u64::from(range.step()) * 60;
    Some(Response::Host {
        reply: Reply::Metrics(Box::new(FleetMetrics {
            range,
            step_seconds,
            end: (u64::from(last) + 1) * step_seconds,
            machines: totals.machines,
            total: totals.agents,
            hosts: fleet.hosts(&devices, range, last),
        })),
    })
}
