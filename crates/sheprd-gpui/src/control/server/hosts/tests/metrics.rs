use super::*;
use crate::{
    control::{
        protocol::hosts::{FleetMetrics, MetricsFault, MetricsRange},
        server::hosts::metrics::answer,
    },
    devices_overview::fleet,
};
use sheprd_client::link::ops::Metrics;
use std::time::{Instant, SystemTime};

fn metrics(view: &Entity<SheprdWindow>, cx: &mut VisualTestContext) -> FleetMetrics {
    let response = cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            answer(view, MetricsRange::Hour, &mut None, Instant::now(), cx)
        })
    });
    match response {
        Some(Response::Host {
            reply: Reply::Metrics(metrics),
        }) => *metrics,
        other => panic!("{other:?}"),
    }
}

#[gpui::test]
fn metrics_sum_what_the_hosts_answered(cx: &mut TestAppContext) {
    let (view, cx) = window(cx);
    let none = metrics(&view, cx);
    assert_eq!((none.machines, none.step_seconds), (0, 60));
    assert!(none.hosts.iter().all(|host| host.agents.is_none()));

    cx.update(|_, cx| {
        view.update(cx, |view, _| {
            let range = MetricsRange::Hour;
            let steps = range.steps();
            let device = view.overview_devices().remove(0);
            let answer = Metrics {
                machine: "a".into(),
                last_step: fleet::step(range, SystemTime::now()),
                cpu: vec![Some(20); steps],
                memory: vec![Some(40); steps],
                working: vec![Some(2); steps],
                waiting: vec![Some(1); steps],
                working_seconds: vec![Some(120); steps],
                waiting_seconds: vec![Some(60); steps],
            };
            let fleet = &mut view.devices_overview.fleet;
            fleet.set(&device, range, Ok(answer));
            // The last answer stays when a later read fails.
            fleet.set(&device, range, Err(MetricsFault::Failed));
        })
    });
    let some = metrics(&view, cx);
    assert_eq!(some.machines, 1);
    assert_eq!(some.total.working_seconds, 7200);
    assert_eq!(some.total.peak(), 2);
    assert_eq!(some.hosts[0].fault, Some(MetricsFault::Failed));
    assert!(some.hosts[0].agents.is_some());
}
