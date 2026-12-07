use super::*;
use crate::{
    system_load::{Disk, Memory, Sample},
    usage::Host,
};
use sheprd_client::ConnectTarget;

fn sample(cpu: f32, available_gb: u64, total_gb: u64) -> Sample {
    Sample {
        cpu: Some(cpu),
        memory: Some(Memory {
            used: 4 << 30,
            total: 16 << 30,
        }),
        disk: Some(Disk {
            available: available_gb << 30,
            total: total_gb << 30,
        }),
        ..Sample::default()
    }
}

/// Each device row carries its own host's disk space while the sidebar shows
/// it, whether or not CPU and memory show, and none once the sidebar's disk
/// setting is off, whatever the status bar's says.
#[gpui::test]
fn each_device_carries_its_own_disk_while_the_sidebar_shows_it(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = crate::sidebar::layout_tests::fixture_window(window, cx);
        let target = ConnectTarget::Ssh {
            target: "me@100.84.59.116".into(),
            session: "default".into(),
        };
        let remote = Host::load_of(&target).unwrap();
        view.endpoints.push(crate::endpoint::Endpoint::new(
            "ssh:test".into(),
            "Remote".into(),
            target,
            true,
        ));
        view.system_load.record(Host::Local, sample(10., 50, 100));
        view.system_load.record(remote, sample(20., 10, 100));
        view.config.show_system_load = false;
        view.config.show_disk_space = true;
        view.config.show_sidebar_disk_space = true;
        view
    });
    view.update(cx, |view, cx| {
        let loads = |view: &SheprdWindow, cx: &App| -> Vec<Value> {
            let state = view.hosted_state(cx);
            let devices = state.main["devices"].as_array().unwrap().clone();
            assert_eq!(devices.len(), 2, "{devices:?}");
            devices
                .iter()
                .map(|device| {
                    let id = device["id"].as_str().unwrap_or_default();
                    state.device_load[id].clone()
                })
                .collect()
        };

        // Disk alone: CPU and memory are hidden.
        let disk_only = loads(view, cx);
        assert!((disk_only[0]["disk"]["used"].as_f64().unwrap() - 50.).abs() < 1e-6);
        assert!((disk_only[1]["disk"]["used"].as_f64().unwrap() - 90.).abs() < 1e-6);
        assert!(disk_only.iter().all(|load| load["cpu"].is_null()));

        view.config.show_system_load = true;
        let both = loads(view, cx);
        assert_eq!(both[1]["cpu"].as_f64(), Some(20.));
        assert!((both[1]["disk"]["used"].as_f64().unwrap() - 90.).abs() < 1e-6);

        // The sidebar's own setting hides it; the status bar's does not count.
        view.config.show_sidebar_disk_space = false;
        let hidden = loads(view, cx);
        assert!(hidden.iter().all(|load| load["disk"].is_null()));
        assert_eq!(hidden[0]["cpu"].as_f64(), Some(10.));
    });
}
