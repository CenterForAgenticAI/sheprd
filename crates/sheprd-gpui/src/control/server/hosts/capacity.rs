//! `capacity`: every sampled device's CPU and memory over a range, read from
//! the app's capacity history, with the same verdicts the Usage section's
//! Machines page shows.

use crate::{
    SheprdWindow,
    capacity::{self, Range},
    control::protocol::{
        Response,
        hosts::{CAPACITY_SLOT_SECONDS, Capacity, CapacityHost, Reply},
    },
};
use std::time::SystemTime;

pub(super) fn reply(view: &SheprdWindow, range: Range, now: SystemTime) -> Response {
    let slot = capacity::slot(now);
    let devices = view.overview_devices();
    let rows =
        capacity::read(|store| crate::usage::machines::prepare(store, &devices, range, slot));
    let hosts: Vec<CapacityHost> = rows
        .iter()
        .flatten()
        .filter_map(|row| Some((row, row.judgement?)))
        .map(|(row, judgement)| CapacityHost {
            id: row.id.clone(),
            host: row.label.clone(),
            verdict: judgement.verdict,
            reason: judgement.reason,
            cpu_peak: capacity::busy(&row.series.cpu),
            memory_peak: capacity::busy(&row.series.memory),
            cpu: row.series.cpu.clone(),
            memory: row.series.memory.clone(),
        })
        .collect();
    let recorded = hosts
        .iter()
        .any(|host| host.cpu.iter().chain(&host.memory).any(Option::is_some));
    let note = if rows.is_none() {
        Some("This app keeps no capacity history".to_owned())
    } else if hosts.is_empty() {
        Some("No device has a host to sample".to_owned())
    } else if !view.config.record_capacity {
        Some("Recording is off (record_capacity = false); this is what was saved".to_owned())
    } else if !recorded {
        Some(
            "Nothing recorded in this range yet: Sheprd records CPU and memory while it runs"
                .to_owned(),
        )
    } else {
        None
    };
    Response::Host {
        reply: Reply::Capacity(Box::new(Capacity {
            range,
            step_seconds: range.step_seconds(),
            end: (slot + 1) * CAPACITY_SLOT_SECONDS,
            hosts,
            note,
        })),
    }
}
