use crate::app::hosts_page::{Change, HostsPage, Key, Listing, PARALLEL, Target};
use sheprd_machine_host::remote::inventory::{Error, Host, MachineInfo, MachineState};

fn key(id: usize) -> Key {
    Key::Desktop(format!("ssh:{id}"))
}

#[test]
fn inventory_standalone_hosts_work_without_desktop_and_removal_ignores_late_replies() {
    let mut page = HostsPage::default();
    page.discovered(Ok(vec!["mini".into()]), Err(Error::MissingState));
    assert_eq!(page.next_host(), Some(Target::Saved("mini".into())));
    page.changed(Change::Remove, "mini".into());
    page.received(
        Key::Saved("mini".into()),
        Listing::failed(Error::Unexpected),
    );
    assert!(!page.busy());
    assert!(page.listings.is_empty());
    page.changed(Change::Add, "new".into());
    assert_eq!(page.next_host(), Some(Target::Saved("new".into())));
}

fn host(id: usize, status: &str) -> Host {
    Host {
        id: format!("ssh:{id}"),
        label: format!("Mini {id}"),
        status: status.into(),
        window: 1,
    }
}

#[test]
fn inventory_limits_concurrency_and_ignores_disabled_hosts() {
    let mut page = HostsPage::default();
    let mut hosts = vec![host(0, "disabled")];
    hosts.extend((1..=PARALLEL + 1).map(|n| host(n, "online")));
    page.discovered(Ok(vec![]), Ok(hosts));
    for n in 1..=PARALLEL {
        assert_eq!(page.next_host(), Some(Target::Desktop(host(n, "online"))));
    }
    assert_eq!(page.next_host(), None);
    page.received(key(2), Listing::failed(Error::Unexpected));
    assert_eq!(
        page.next_host(),
        Some(Target::Desktop(host(PARALLEL + 1, "online")))
    );
    assert!(page.busy());
    for n in (1..=PARALLEL + 1).filter(|n| *n != 2) {
        page.received(key(n), Listing::Machines(vec![]));
    }
    assert!(!page.busy());
    assert!(page.finished.is_some());
    assert!(matches!(page.listings[&key(2)], Listing::Failed(_)));
    assert!(matches!(page.listings[&key(1)], Listing::Machines(ref v) if v.is_empty()));
    assert!(!page.listings.contains_key(&key(0)));
}

#[test]
fn inventory_keeps_names_scoped_and_drops_stale_results() -> serde_json::Result<()> {
    let mut page = HostsPage::default();
    let machine: MachineInfo = serde_json::from_str(
        r#"{"name":"default","state":"running","cpus":4,"memory_gib":8,"display":"fit","disk_bytes":0}"#,
    )?;
    page.discovered(Ok(vec![]), Ok(vec![host(1, "online"), host(2, "online")]));
    assert!(page.next_host().is_some());
    assert!(page.next_host().is_some());
    let mut stopped = machine.clone();
    stopped.state = MachineState::Stopped;
    page.received(key(2), Listing::Machines(vec![stopped]));
    page.received(key(1), Listing::Machines(vec![machine]));
    assert!(
        matches!(page.listings[&key(1)], Listing::Machines(ref v) if v[0].state == MachineState::Running)
    );
    assert!(
        matches!(page.listings[&key(2)], Listing::Machines(ref v) if v[0].state == MachineState::Stopped)
    );
    page.discovered(Ok(vec![]), Ok(vec![host(1, "reconnecting")]));
    assert!(!page.busy());
    assert!(page.listings.is_empty());
    page.discovered(Ok(vec![]), Err(Error::MissingState));
    assert!(page.hosts.is_empty());
    assert!(page.problem.is_none());
    Ok(())
}

#[cfg(debug_assertions)]
#[gpui::test]
fn inventory_opens_from_sidebar_even_when_local_broker_is_down(cx: &mut gpui::TestAppContext) {
    use crate::app::{
        shell::{AppView, Data},
        theme,
    };
    use gpui::{VisualTestContext, WindowAppearance};
    use sheprd_vm_menubar::{clock::Clock, model::BrokerSnapshot};
    cx.update(|cx| {
        gpui_kit::init(cx);
        theme::apply(WindowAppearance::Light, cx);
    });
    let window = cx.add_window(|_, cx| {
        let mut view = AppView::with_data(
            Data {
                snapshot: BrokerSnapshot::default(),
                history: None,
                agent_log: None,
                now_ms: 0,
            },
            Clock {
                zone: chrono::Local,
                twelve_hour: false,
            },
            cx,
        );
        view.hosts.discovered(
            Ok(vec!["mini".into()]),
            Ok(vec![host(1, "online"), host(2, "disabled")]),
        );
        view.hosts.listings.insert(
            Key::Saved("mini".into()),
            Listing::failed(Error::Unexpected),
        );
        view
    });
    let Ok(view) = window.entity(cx) else {
        panic!("missing inventory window")
    };
    let mut visual = VisualTestContext::from_window(window.into(), cx);
    visual.run_until_parked();
    let Some(nav) = visual.debug_bounds("nav-hosts") else {
        panic!("missing All hosts")
    };
    visual.simulate_click(nav.center(), Default::default());
    visual.run_until_parked();
    for selector in [
        "host-local",
        "saved-mini",
        "host-ssh:1",
        "host-ssh:2",
        "add-host",
    ] {
        assert!(
            visual.debug_bounds(selector).is_some(),
            "missing {selector}"
        );
    }
    let Some(install) = visual.debug_bounds("install-mini") else {
        panic!("missing install action")
    };
    visual.simulate_click(install.center(), Default::default());
    visual.run_until_parked();
    visual.update(|window, cx| {
        view.update(cx, |view, cx| {
            assert!(matches!(&view.sheet, Some(crate::app::sheets::Sheet::InstallHost(host)) if host == "mini"));
            assert!(view.hosts.install.is_none());
            assert!(!view.can_install_host("Mini 1"));
            view.close_sheet(window, cx);
        });
    });
    visual.run_until_parked();
    let Some(add) = visual.debug_bounds("add-host") else {
        panic!("missing add host")
    };
    visual.simulate_click(add.center(), Default::default());
    visual.run_until_parked();
    visual.update(|window, cx| {
        view.update(cx, |view, cx| {
            let Some(crate::app::sheets::Sheet::AddHost(field)) = &view.sheet else {
                panic!("expected SSH host form")
            };
            for name in ["", "mini", "-oBad", "me@server"] {
                field
                    .input
                    .update(cx, |input, cx| input.set_value(name, window, cx));
                assert_eq!(
                    view.new_host(field, cx).as_deref(),
                    (name == "me@server").then_some(name)
                );
            }
        });
    });
}
