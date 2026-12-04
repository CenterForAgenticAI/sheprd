use super::*;
use crate::{
    config::status_bar::Detail, sidebar::layout_tests::fixture_window, system_load::sample::Disk,
};
use gpui::TestAppContext;

fn sample(disk: Option<Disk>) -> Sample {
    Sample {
        cpu: Some(10.),
        memory: Some(Memory {
            used: 4 << 30,
            total: 16 << 30,
        }),
        disk,
        ..Sample::default()
    }
}

const NEARLY_FULL: Disk = Disk {
    available: 10 << 30,
    total: 100 << 30,
};

#[gpui::test]
fn the_bar_state_carries_disk_space_while_shown(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = fixture_window(window, cx);
        view.config.show_system_load = true;
        view.config.show_disk_space = true;
        view.config.status_bar.disk_detail = Detail::Detailed;
        view.system_load
            .record(Host::Local, sample(Some(NEARLY_FULL)));
        view
    });
    view.update(cx, |view, _| {
        let load = view.hosted_load();
        let disk = &load["disk"];
        assert!((disk["used"].as_f64().unwrap() - 90.).abs() < 1e-6);
        assert_eq!(disk["available"].as_u64(), Some(NEARLY_FULL.available));
        assert_eq!(disk["total"].as_u64(), Some(NEARLY_FULL.total));
        // Past critical (90%), the color switches to danger.
        let danger = crate::sidebar::hosted::hex(view.theme.ink(view.theme.palette[1]));
        assert_eq!(disk["color"], danger.as_str());
        assert!((disk["meter"]["used"].as_f64().unwrap() - 0.9).abs() < 1e-6);
        assert_eq!(load["cpu"].as_f64(), Some(10.));

        view.config.status_bar.disk_detail = Detail::Compact;
        let compact = view.hosted_load();
        assert!(compact["disk"].get("meter").is_none());

        // Disk alone, with CPU and memory hidden.
        view.config.show_system_load = false;
        let alone = view.hosted_load();
        assert!(alone.get("cpu").is_none());
        assert!((alone["disk"]["used"].as_f64().unwrap() - 90.).abs() < 1e-6);

        view.config.show_disk_space = false;
        assert!(view.hosted_load().is_null());
    });
}

#[gpui::test]
fn a_host_without_disk_sends_no_disk(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = fixture_window(window, cx);
        view.config.show_system_load = true;
        view.config.show_disk_space = true;
        view.system_load.record(Host::Local, sample(None));
        view
    });
    view.update(cx, |view, _| {
        assert!(view.hosted_load().get("disk").is_none());
    });
}
