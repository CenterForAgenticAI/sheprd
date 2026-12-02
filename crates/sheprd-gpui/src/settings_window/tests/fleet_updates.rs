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
