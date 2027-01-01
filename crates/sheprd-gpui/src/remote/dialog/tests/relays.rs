//! Desktop pairing supplies the defaults in one step. A command still
//! asks, and both paths wait for the service change before requesting a QR.

use super::*;
use crate::config::{
    preferences::Preference,
    remote::{Edit, sheprd_relays},
};
use crate::remote::Health;
use sheprd_remote_control::control::{RelayState, Status};

/// The daemon's status, reporting Sheprd's relays standing by once it
/// runs with them.
pub(super) fn status(restarted: bool) -> Status {
    let relays = if restarted {
        sheprd_relays()
            .into_iter()
            .map(|relay| (relay.endpoint, RelayState::Standby.into()))
            .collect()
    } else {
        Default::default()
    };
    Status {
        boot_id: String::new(),
        address_details: Default::default(),
        version: "dev".into(),
        port: 7443,
        port_held_by: None,
        local_reached: Vec::new(),
        addresses: vec!["https://192.168.1.20:7443".into()],
        fingerprint: "5F:2A:C1:9E".into(),
        computer: String::new(),
        herdr: true,
        chats: 0,
        devices: 0,
        connected: 0,
        relays,
        github_asks: 0,
        voice_asks: 0,
        shares: Default::default(),
        web: None,
        hooks: None,
    }
}

fn daemon(_: &Path, request: &Request) -> Result<Response, control::Error> {
    Ok(match request {
        Request::Status => Response::Status(status(true)),
        Request::Pair => Response::Offer(offer()),
        Request::Pairing { .. } => Response::Pairing(PairingState::Waiting {
            expires_in_ms: 60_000,
            nearby_code: None,
        }),
        _ => Response::Done,
    })
}

/// Whether the dialog asked the daemon for a QR: tests run at once, so each
/// reads its own dialog rather than a shared log.
fn asked_for_a_qr(view: &Entity<PairingWindow>, cx: &mut VisualTestContext) -> bool {
    !matches!(phase(view, cx), Phase::Requesting)
}

/// The pairing window with `[remote] relays` unset, the dialog open.
fn undecided(cx: &mut TestAppContext) -> (Entity<PairingWindow>, &mut VisualTestContext) {
    let remote = RemoteConfig {
        relays: None,
        ..on()
    };
    let (view, cx) = window_with(cx, remote, daemon, None);
    wait(cx);
    draw(cx);
    (view, cx)
}

fn saved(view: &Entity<PairingWindow>, cx: &mut VisualTestContext) -> Vec<Preference> {
    view.read_with(cx, |view, _| view.dialog.saved_setup.clone())
}

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let at = cx.debug_bounds(selector).unwrap().center();
    cx.simulate_click(at, Modifiers::default());
    draw(cx);
}

#[gpui::test]
fn a_command_asks_before_any_qr(cx: &mut TestAppContext) {
    let (view, cx) = undecided(cx);
    assert!(cx.debug_bounds("remote-pair-relays").is_some());
    assert!(cx.debug_bounds("remote-pair-relays-on").is_some());
    assert!(cx.debug_bounds("remote-pair-qr").is_none());
    assert!(!asked_for_a_qr(&view, cx));
}

#[gpui::test]
fn only_this_network_saves_none_and_shows_the_qr_when_applied(cx: &mut TestAppContext) {
    let (view, cx) = undecided(cx);
    click(cx, "remote-pair-relays-off");
    assert_eq!(
        saved(&view, cx),
        [Preference::Remote(Edit::Relays(Vec::new()))]
    );
    cx.update(|_, cx| Supervisor::apply_config_for_tests(cx, on()));
    wait(cx);
    wait(cx);
    assert!(matches!(phase(&view, cx), Phase::Showing { .. }));
    draw(cx);
    assert!(cx.debug_bounds("remote-pair-relays").is_none());
    assert!(cx.debug_bounds("remote-pair-qr").is_some());
}

#[gpui::test]
fn enabling_saves_sheprds_relays_and_waits_for_the_daemon_to_run_with_them(
    cx: &mut TestAppContext,
) {
    let (view, cx) = undecided(cx);
    let report = |cx: &mut VisualTestContext, restarted| {
        cx.update(|_, cx| {
            Supervisor::set_health(cx, Health::Running(Box::new(status(restarted))), None);
        });
    };
    // Another computer already shared the same relays with this one, so
    // the daemon reports them before its own settings name them.
    report(cx, true);
    click(cx, "remote-pair-relays-on");
    assert_eq!(
        saved(&view, cx),
        [Preference::Remote(Edit::Relays(sheprd_relays()))]
    );
    assert!(cx.debug_bounds("remote-pair-relays-enabling").is_some());
    // The service still runs without them: no QR its restart would void.
    wait(cx);
    assert!(!asked_for_a_qr(&view, cx));
    // The saved settings applied, the service restarted: the pairing starts.
    let applied = view.read_with(cx, |view, _| RemoteConfig {
        relays: Some(sheprd_relays()),
        ..view.config.remote.clone()
    });
    cx.update(|_, cx| Supervisor::apply_config_for_tests(cx, applied));
    wait(cx);
    wait(cx);
    assert!(asked_for_a_qr(&view, cx));
    assert!(matches!(phase(&view, cx), Phase::Showing { .. }));
    draw(cx);
    assert!(cx.debug_bounds("remote-pair-qr").is_some());
}

#[gpui::test]
fn desktop_pairing_starts_the_service_with_public_relays_before_the_qr(cx: &mut TestAppContext) {
    let (view, cx) = pairing_window(cx, RemoteConfig::default(), daemon, Start::Desktop);
    assert_eq!(saved(&view, cx), [Preference::PairDevice]);
    draw(cx);
    assert!(cx.debug_bounds("remote-pair-relays-enabling").is_some());
    assert!(cx.debug_bounds("remote-pair-relays").is_none());
    wait(cx);
    assert!(!asked_for_a_qr(&view, cx));
    let applied = RemoteConfig {
        relays: Some(sheprd_relays()),
        ..on()
    };
    cx.update(|_, cx| Supervisor::apply_config_for_tests(cx, applied));
    wait(cx);
    wait(cx);
    assert!(matches!(phase(&view, cx), Phase::Showing { .. }));
    draw(cx);
    assert!(cx.debug_bounds("remote-pair-qr").is_some());
}

#[gpui::test]
fn desktop_adds_unset_relays_even_when_remote_control_is_already_on(cx: &mut TestAppContext) {
    let remote = RemoteConfig {
        relays: None,
        ..on()
    };
    let (view, cx) = pairing_window(cx, remote, daemon, Start::Desktop);
    assert_eq!(saved(&view, cx), [Preference::PairDevice]);
    wait(cx);
    assert!(!asked_for_a_qr(&view, cx));
}

#[gpui::test]
fn an_unapplied_save_fails_in_place_and_can_be_retried(cx: &mut TestAppContext) {
    let (view, cx) = pairing_window(
        cx,
        RemoteConfig {
            enabled: false,
            ..on()
        },
        daemon,
        Start::Desktop,
    );
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_secs(31));
    cx.run_until_parked();
    assert!(matches!(phase(&view, cx), Phase::Failed { .. }));
    draw(cx);
    click(cx, "remote-pair-retry");
    assert_eq!(
        saved(&view, cx),
        [Preference::PairDevice, Preference::PairDevice]
    );
    assert!(cx.debug_bounds("remote-pair-relays-enabling").is_some());
    cx.update(|_, cx| Supervisor::apply_config_for_tests(cx, on()));
    wait(cx);
    wait(cx);
    assert!(matches!(phase(&view, cx), Phase::Showing { .. }));
}

#[gpui::test]
fn a_daemon_that_never_reports_them_is_asked_for_a_qr_anyway(cx: &mut TestAppContext) {
    fn older(path: &Path, request: &Request) -> Result<Response, control::Error> {
        if matches!(request, Request::Status) {
            return Ok(Response::Status(status(false)));
        }
        daemon(path, request)
    }
    let remote = RemoteConfig {
        relays: None,
        ..on()
    };
    let (view, cx) = pairing_window(cx, remote, older, Start::Desktop);
    let applied = RemoteConfig {
        relays: Some(sheprd_relays()),
        ..on()
    };
    cx.update(|_, cx| Supervisor::apply_config_for_tests(cx, applied));
    wait(cx);
    assert!(!asked_for_a_qr(&view, cx));
    cx.executor().advance_clock(Duration::from_secs(31));
    cx.run_until_parked();
    assert!(matches!(phase(&view, cx), Phase::Showing { .. }));
}

#[gpui::test]
fn reopening_during_startup_waits_for_the_saved_relays_without_writing_again(
    cx: &mut TestAppContext,
) {
    let remote = RemoteConfig {
        relays: Some(sheprd_relays()),
        ..on()
    };
    let (view, cx) = pairing_window(cx, remote, daemon, Start::Desktop);
    cx.run_until_parked();
    draw(cx);
    assert!(cx.debug_bounds("remote-pair-relays").is_none());
    assert!(cx.debug_bounds("remote-pair-relays-enabling").is_some());
    assert!(!asked_for_a_qr(&view, cx));
    cx.update(|_, cx| Supervisor::set_health(cx, Health::Running(Box::new(status(false))), None));
    wait(cx);
    assert!(!asked_for_a_qr(&view, cx));
    cx.update(|_, cx| Supervisor::set_health(cx, Health::Running(Box::new(status(true))), None));
    wait(cx);
    assert!(matches!(phase(&view, cx), Phase::Showing { .. }));
    assert!(saved(&view, cx).is_empty());
}

#[gpui::test]
fn desktop_click_takes_over_a_scripted_off_window_only_once(cx: &mut TestAppContext) {
    let (main, cx) = main_window(cx, false, daemon);
    for _ in 0..2 {
        main.update_in(cx, |view, window, cx| {
            view.command_from_script(crate::controls::Command::RemotePair, window, cx);
        });
        cx.run_until_parked();
    }
    let handle = cx.update(|_, cx| cx.global::<PairingWindowHandle>().0.unwrap());
    handle
        .read_with(cx, |view, _| {
            assert_eq!(view.dialog.pairing.phase(), &Phase::Off);
            assert!(view.dialog.saved_setup.is_empty());
        })
        .unwrap();
    for _ in 0..2 {
        main.update(cx, |view, cx| view.open_remote_pairing(cx));
        cx.run_until_parked();
    }
    assert_eq!(cx.windows().len(), 2);
    handle
        .read_with(cx, |view, _| {
            assert_eq!(view.dialog.pairing.phase(), &Phase::Requesting);
            assert_eq!(view.dialog.saved_setup, [Preference::PairDevice]);
        })
        .unwrap();
    cx.update(|_, cx| Supervisor::apply_config_for_tests(cx, on()));
    wait(cx);
    wait(cx);
    main.update(cx, |view, cx| view.open_remote_pairing(cx));
    cx.run_until_parked();
    handle
        .read_with(cx, |view, _| {
            assert!(matches!(view.dialog.pairing.phase(), Phase::Showing { .. }));
            assert_eq!(view.dialog.saved_setup, [Preference::PairDevice]);
        })
        .unwrap();
}

#[gpui::test]
fn reopening_with_local_only_settings_can_retry_without_changing_them(cx: &mut TestAppContext) {
    let (view, cx) = pairing_window(cx, on(), daemon, Start::Desktop);
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_secs(31));
    cx.run_until_parked();
    assert!(matches!(phase(&view, cx), Phase::Failed { .. }));
    cx.update(|_, cx| Supervisor::set_health(cx, Health::Running(Box::new(status(false))), None));
    draw(cx);
    click(cx, "remote-pair-retry");
    cx.run_until_parked();
    assert!(matches!(phase(&view, cx), Phase::Showing { .. }));
    assert!(saved(&view, cx).is_empty());
}
