//! While `[remote] relays` is unset, the dialog asks whether to use
//! Sheprd's relays before it asks the daemon for a QR, saves the answer,
//! and, after enabling, waits for the restarted daemon to report them.

use super::*;
use crate::config::remote::{Relay, sheprd_relays};
use crate::remote::Health;
use sheprd_remote_control::control::{RelayState, Status};

/// Whether the daemon reports Sheprd's relays, as one does when another
/// computer shared them. Only the enabling test turns it on; no other test
/// here reaches the point where it matters.
static SHARED: AtomicBool = AtomicBool::new(false);

/// The daemon's status, reporting Sheprd's relays standing by once it
/// runs with them.
fn status(restarted: bool) -> Status {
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
    }
}

fn daemon(_: &Path, request: &Request) -> Result<Response, control::Error> {
    Ok(match request {
        Request::Status => Response::Status(status(SHARED.load(Ordering::SeqCst))),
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
fn asked_for_a_qr(view: &Entity<SheprdWindow>, cx: &mut VisualTestContext) -> bool {
    !matches!(phase(view, cx), Phase::Requesting)
}

/// The pairing window with `[remote] relays` unset, the dialog open.
fn undecided(cx: &mut TestAppContext) -> (Entity<SheprdWindow>, &mut VisualTestContext) {
    let (view, cx) = window(cx, true, daemon);
    view.update(cx, |view, _| view.config.remote.relays = None);
    open(&view, cx);
    wait(cx);
    draw(cx);
    (view, cx)
}

fn saved(view: &Entity<SheprdWindow>, cx: &mut VisualTestContext) -> Vec<Vec<Relay>> {
    view.read_with(cx, |view, _| {
        view.menu
            .remote_pairing
            .as_ref()
            .unwrap()
            .saved_relays
            .clone()
    })
}

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let at = cx.debug_bounds(selector).unwrap().center();
    cx.simulate_click(at, Modifiers::default());
    draw(cx);
}

#[gpui::test]
fn undecided_asks_before_any_qr(cx: &mut TestAppContext) {
    let (view, cx) = undecided(cx);
    assert!(cx.debug_bounds("remote-pair-relays").is_some());
    assert!(cx.debug_bounds("remote-pair-relays-on").is_some());
    assert!(cx.debug_bounds("remote-pair-qr").is_none());
    assert!(!asked_for_a_qr(&view, cx));
}

#[gpui::test]
fn only_this_network_saves_none_and_shows_the_qr_at_once(cx: &mut TestAppContext) {
    let (view, cx) = undecided(cx);
    click(cx, "remote-pair-relays-off");
    assert_eq!(saved(&view, cx), [Vec::<Relay>::new()]);
    cx.run_until_parked();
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
    SHARED.store(true, Ordering::SeqCst);
    report(cx, true);
    click(cx, "remote-pair-relays-on");
    assert_eq!(saved(&view, cx), [sheprd_relays()]);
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
fn a_daemon_that_never_reports_them_is_asked_for_a_qr_anyway(cx: &mut TestAppContext) {
    let (view, cx) = undecided(cx);
    click(cx, "remote-pair-relays-on");
    cx.executor().advance_clock(Duration::from_secs(31));
    cx.run_until_parked();
    assert!(asked_for_a_qr(&view, cx));
    assert!(matches!(phase(&view, cx), Phase::Showing { .. }));
}

#[gpui::test]
fn a_decided_setting_is_never_asked(cx: &mut TestAppContext) {
    let (view, cx) = window(cx, true, daemon);
    view.update(cx, |view, _| {
        view.config.remote.relays = Some(sheprd_relays());
    });
    open(&view, cx);
    cx.run_until_parked();
    draw(cx);
    assert!(cx.debug_bounds("remote-pair-relays").is_none());
    assert!(matches!(phase(&view, cx), Phase::Showing { .. }));
}
