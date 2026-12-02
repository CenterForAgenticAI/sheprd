//! Settings > Fleet: the fleet-wide Sheprd update row and offered-update card
//! read from the source window and confirm before starting updates.
use super::fleet::{page, serial};
use super::remote_control::{click, draw};
use super::*;
use crate::{
    automations::{Machine, Wanted},
    endpoint::Endpoint,
    fleet::{Fleet, Standing},
    remote_update::{Phase, Remote},
    sidebar::layout_tests::fixture_window,
    teleport::Host,
};
use sheprd_client::ConnectTarget;

fn seed_fleet_host<'a>(
    cx: &'a mut TestAppContext,
    phase: Phase,
    latest: Option<&str>,
) -> (Entity<SheprdWindow>, &'a mut VisualTestContext) {
    let (source, _) = cx.add_window_view(fixture_window);
    let view_cx = page(cx, true);
    let settings = view_cx
        .update(|_, cx| {
            cx.windows()
                .into_iter()
                .find_map(|w| w.downcast::<SettingsWindow>())
        })
        .unwrap();
    settings
        .update(view_cx, |view, _, cx| {
            view.retarget_source(source.downgrade(), cx);
        })
        .unwrap();
    view_cx.update(|_, cx| {
        source.update(cx, |win, cx| {
            let target = ConnectTarget::Ssh {
                target: "me@studio".into(),
                session: "default".into(),
            };
            let machine = Machine::of(&target).unwrap();
            let mut endpoint =
                Endpoint::new("ssh:studio".into(), "Studio".into(), target.clone(), true);
            endpoint.never_connect();
            endpoint.live.status = crate::state::ConnectionStatus::Connected;
            endpoint.live.snapshot = win.live.snapshot.clone();
            win.endpoints.push(endpoint);
            win.remote_updates.install_for_test(
                Wanted {
                    machine,
                    label: "Studio".into(),
                    endpoint: Some("ssh:studio".into()),
                    host: Host::new(&target).unwrap(),
                },
                Ok(Remote {
                    phase,
                    latest: latest.map(str::to_owned),
                    current: Some("20261101.1".into()),
                    detail: None,
                }),
            );
            Fleet::set_standing(cx, "ssh:studio", Standing::Member);
        });
    });
    view_cx.run_until_parked();
    draw(view_cx);
    (source, view_cx)
}

#[gpui::test]
fn settings_fleet_shows_update_row_with_inline_confirm_when_current(cx: &mut TestAppContext) {
    let _serial = serial();
    let (_source, cx) = seed_fleet_host(cx, Phase::Current, None);
    assert!(cx.debug_bounds("fleet-update-row").is_some());
    assert!(cx.debug_bounds("fleet-update-all").is_some());
    assert!(cx.debug_bounds("fleet-update-card").is_none());

    click(cx, "fleet-update-all");
    draw(cx);
    assert!(cx.debug_bounds("fleet-update-confirm").is_some());
    assert!(cx.debug_bounds("fleet-update-cancel").is_some());

    click(cx, "fleet-update-cancel");
    draw(cx);
    assert!(cx.debug_bounds("fleet-update-confirm").is_none());
    assert!(cx.debug_bounds("fleet-update-all").is_some());
}

#[gpui::test]
fn settings_fleet_shows_update_card_when_a_fleet_computer_offers_an_update(
    cx: &mut TestAppContext,
) {
    let _serial = serial();
    let (_source, cx) = seed_fleet_host(cx, Phase::Offered, Some("20261109.2"));
    assert!(cx.debug_bounds("fleet-update-card").is_some());
    assert!(cx.debug_bounds("fleet-update-card-run").is_some());
    assert!(cx.debug_bounds("fleet-update-row").is_none());
}

#[gpui::test]
fn settings_fleet_redraws_when_source_remote_update_state_changes(cx: &mut TestAppContext) {
    let _serial = serial();
    let (source, cx) = seed_fleet_host(cx, Phase::Current, None);
    assert!(cx.debug_bounds("fleet-update-row").is_some());
    assert!(cx.debug_bounds("fleet-update-card").is_none());

    // Source window observes a new release and notifies: Settings > Fleet must
    // redraw via `source_changed` without any fleet refresh.
    cx.update(|_, cx| {
        source.update(cx, |win, cx| {
            let target = ConnectTarget::Ssh {
                target: "me@studio".into(),
                session: "default".into(),
            };
            win.remote_updates.install_for_test(
                Wanted {
                    machine: Machine::of(&target).unwrap(),
                    label: "Studio".into(),
                    endpoint: Some("ssh:studio".into()),
                    host: Host::new(&target).unwrap(),
                },
                Ok(Remote {
                    phase: Phase::Offered,
                    latest: Some("20261109.2".into()),
                    current: Some("20261101.1".into()),
                    detail: None,
                }),
            );
            cx.notify();
        });
    });
    cx.run_until_parked();
    draw(cx);
    assert!(cx.debug_bounds("fleet-update-card").is_some());
    assert!(cx.debug_bounds("fleet-update-row").is_none());
}

#[gpui::test]
fn settings_fleet_shows_running_title_when_one_host_updates_and_another_is_current(
    cx: &mut TestAppContext,
) {
    let _serial = serial();
    let (source, cx) = seed_fleet_host(cx, Phase::Working, None);
    // Add a second fleet computer that is Current (eligible), so `updating == 1`
    // and `count == 1` while `offered == 0` and `failed == 0`.
    cx.update(|_, cx| {
        source.update(cx, |win, cx| {
            let target = ConnectTarget::Ssh {
                target: "me@mini".into(),
                session: "default".into(),
            };
            let machine = Machine::of(&target).unwrap();
            let mut endpoint =
                Endpoint::new("ssh:mini".into(), "Mini".into(), target.clone(), true);
            endpoint.never_connect();
            endpoint.live.status = crate::state::ConnectionStatus::Connected;
            endpoint.live.snapshot = win.live.snapshot.clone();
            win.endpoints.push(endpoint);
            win.remote_updates.install_for_test(
                Wanted {
                    machine,
                    label: "Mini".into(),
                    endpoint: Some("ssh:mini".into()),
                    host: Host::new(&target).unwrap(),
                },
                Ok(Remote {
                    phase: Phase::Current,
                    latest: None,
                    current: Some("20261101.1".into()),
                    detail: None,
                }),
            );
            Fleet::set_standing(cx, "ssh:mini", Standing::Member);
            cx.notify();
        });
    });
    cx.run_until_parked();
    draw(cx);
    let summary = cx.update(|_, cx| {
        let view = Fleet::view(cx).unwrap().clone();
        source.read(cx).fleet_update_summary(&view, cx)
    });
    assert_eq!(summary.updating, 1);
    assert_eq!(summary.failed, 0);
    assert_eq!(summary.offered(), 0);
    assert_eq!(summary.batch.items.len(), 1);
    let title = pages::fleet::updates::fleet_update_card_title(
        summary.offered(),
        summary.failed,
        summary.updating,
    );
    assert!(title.contains("Updating"), "{title}");
    assert!(!title.contains("did not finish"), "{title}");
    assert!(cx.debug_bounds("fleet-update-card").is_some());
    assert!(cx.debug_bounds("fleet-update-card-run").is_some());
}
