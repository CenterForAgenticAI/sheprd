use super::*;
use crate::{
    system_load::{Disk, Memory, Sample},
    usage::Host,
};

fn disk_sample() -> Sample {
    Sample {
        cpu: Some(12.),
        memory: Some(Memory {
            used: 4 << 30,
            total: 16 << 30,
        }),
        disk: Some(Disk {
            available: 42 << 30,
            total: 250 << 30,
        }),
        ..Sample::default()
    }
}

/// A host with disk space gets its own line under CPU and memory once
/// `show_sidebar_disk_space` is on, and a status bar item once
/// `show_disk_space` is; each setting works without the other.
#[gpui::test]
fn a_host_with_disk_adds_a_line_and_a_status_item_once_shown(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = fixture_window(window, cx);
        view.live.snapshot = Some(Arc::new(snapshot(1)));
        view.config.show_system_load = true;
        view.config.show_disk_space = true;
        view.config.show_sidebar_disk_space = true;
        view.config.layout.mode =
            crate::config::LayoutMode::from(crate::config::Density::Comfortable);
        view.system_load.record(Host::Local, disk_sample());
        let mut remote = crate::endpoint::Endpoint::new(
            "ssh:test".into(),
            "Remote".into(),
            ConnectTarget::Ssh {
                target: "me@100.84.59.116".into(),
                session: "default".into(),
            },
            true,
        );
        remote.live.snapshot = view.live.snapshot.clone();
        view.endpoints.push(remote);
        view.status_bar_visible = false;
        view
    });
    cx.simulate_resize(size(px(1000.), px(700.)));
    cx.run_until_parked();
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
    let header = cx.debug_bounds("host-local").unwrap();
    let disk_row = cx.debug_bounds("host-disk-local").unwrap();
    assert!(
        header.bottom() >= disk_row.bottom(),
        "{disk_row:?} inside {header:?}"
    );
    let (cpu, disk) = (
        cx.debug_bounds("system-load-cpu").unwrap(),
        cx.debug_bounds("system-load-disk").unwrap(),
    );
    assert!(disk.top() >= cpu.bottom(), "{disk:?} below {cpu:?}");
    assert!((cpu.left() - disk.left()).abs() < px(1.), "columns align");
    assert!(cx.debug_bounds("system-load-disk-free").is_some());
    let with_disk = header.size.height;

    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.status_bar_visible = true;
            cx.notify();
        });
        full_draw(window, cx).clear(cx);
    });
    assert!(cx.debug_bounds("system-load").is_some());
    assert!(cx.debug_bounds("disk-space").is_some());

    // The status bar's setting leaves the sidebar line alone.
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.config.show_disk_space = false;
            cx.notify();
        });
        full_draw(window, cx).clear(cx);
    });
    assert!(cx.debug_bounds("disk-space").is_none());
    assert!(cx.debug_bounds("host-disk-local").is_some());

    // And the sidebar's leaves the status bar alone.
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.config.show_disk_space = true;
            view.config.show_sidebar_disk_space = false;
            cx.notify();
        });
        full_draw(window, cx).clear(cx);
    });
    assert!(cx.debug_bounds("host-disk-local").is_none());
    assert!(cx.debug_bounds("disk-space").is_some());
    assert!(cx.debug_bounds("host-local").unwrap().size.height < with_disk);

    // Without a disk reading the row loses the line and the status bar its item.
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.config.show_sidebar_disk_space = true;
            view.system_load.record(
                Host::Local,
                Sample {
                    disk: None,
                    ..disk_sample()
                },
            );
            cx.notify();
        });
        full_draw(window, cx).clear(cx);
    });
    assert!(cx.debug_bounds("host-disk-local").is_none());
    assert!(cx.debug_bounds("disk-space").is_none());
    assert!(cx.debug_bounds("host-local").unwrap().size.height < with_disk);
}

/// Compact densities have no detail lines; disk gets a gauge after the name
/// instead, even with CPU and memory hidden, so its tooltip has a target.
#[gpui::test]
fn compact_rows_show_a_disk_gauge_without_cpu_and_memory(cx: &mut gpui::TestAppContext) {
    let (_view, cx) = cx.add_window_view(|window, cx| {
        let mut view = fixture_window(window, cx);
        view.live.snapshot = Some(Arc::new(snapshot(1)));
        view.config.show_system_load = false;
        view.config.show_sidebar_disk_space = true;
        view.config.layout.mode = crate::config::LayoutMode::from(crate::config::Density::Compact);
        view.system_load.record(Host::Local, disk_sample());
        let mut remote = crate::endpoint::Endpoint::new(
            "ssh:test".into(),
            "Remote".into(),
            ConnectTarget::Ssh {
                target: "me@100.84.59.116".into(),
                session: "default".into(),
            },
            true,
        );
        remote.live.snapshot = view.live.snapshot.clone();
        view.endpoints.push(remote);
        view.status_bar_visible = false;
        view
    });
    cx.simulate_resize(size(px(1000.), px(700.)));
    cx.run_until_parked();
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
    assert!(
        cx.debug_bounds("host-disk-local").is_none(),
        "no detail line in compact density"
    );
    assert!(
        cx.debug_bounds("system-load-gauges").is_some(),
        "a tooltip target"
    );
    assert!(cx.debug_bounds("system-load-disk-gauge").is_some());
}
