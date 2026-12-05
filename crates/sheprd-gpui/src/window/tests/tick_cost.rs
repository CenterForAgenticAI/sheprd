//! What a window's per-frame tick and a full frame cost as hosts are added.
//! Run by hand: `cargo test -p sheprd-gpui --lib tick_cost -- --ignored --nocapture`.
use super::*;
use std::time::{Duration, Instant};

fn with_hosts(
    hosts: usize,
) -> impl FnOnce(&mut gpui::Window, &mut gpui::Context<SheprdWindow>) -> SheprdWindow {
    move |window, cx| {
        let mut view = fixture_window(window, cx);
        for index in 0..hosts {
            let mut endpoint = crate::endpoint::Endpoint::new(
                format!("ssh:build-{index:02}"),
                format!("build-{index:02}"),
                sheprd_client::ConnectTarget::Ssh {
                    target: format!("me@build-{index:02}"),
                    session: "default".into(),
                },
                true,
            );
            endpoint.never_connect();
            endpoint
                .connection
                .inbox
                .lock()
                .unwrap()
                .apply(sheprd_client::ClientEvent::Snapshot(Arc::new(
                    crate::sidebar::layout_tests::ssh_snapshot(8),
                )));
            view.endpoints.push(endpoint);
        }
        view
    }
}

fn measure(hosts: usize, cx: &mut gpui::TestAppContext) -> (Duration, Duration) {
    let (view, cx) = cx.add_window_view(with_hosts(hosts));
    cx.update(|window, cx| {
        view.update(cx, |view, cx| view.tick(window, cx));
        crate::sidebar::layout_tests::full_draw(window, cx).clear(cx);
    });
    let ticks = 400;
    let tick = cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let started = Instant::now();
            for _ in 0..ticks {
                view.tick(window, cx);
            }
            started.elapsed() / ticks
        })
    });
    let frames = if std::env::var_os("TICK_COST_HOSTS").is_some() {
        300
    } else {
        40
    };
    let frame = cx.update(|window, cx| {
        let started = Instant::now();
        for _ in 0..frames {
            crate::sidebar::layout_tests::full_draw(window, cx).clear(cx);
        }
        started.elapsed() / frames
    });
    (tick, frame)
}

#[gpui::test]
#[ignore = "a measurement, run by hand"]
fn tick_and_frame_cost_by_host_count(cx: &mut gpui::TestAppContext) {
    // `TICK_COST_HOSTS=40` measures one count, long enough to profile.
    let only = std::env::var("TICK_COST_HOSTS")
        .ok()
        .and_then(|n| n.parse().ok());
    for hosts in only.map_or(vec![0, 5, 10, 20, 40], |n| vec![n; 4]) {
        let (tick, frame) = measure(hosts, cx);
        eprintln!("hosts {hosts:>2}: tick {tick:>10.1?}  full frame {frame:>10.1?}");
    }
}
