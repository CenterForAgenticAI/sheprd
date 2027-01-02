#![allow(clippy::unwrap_used)]
use super::*;
use crate::{
    config::{Config, RemoteConfig},
    menu::Page,
    remote::revoke::Revoke,
    sidebar::layout_tests::fixture_window,
};
use core::prelude::v1::test;
use gpui::{TestAppContext, VisualTestContext};
use sheprd_remote_control::control::{
    self, Device, DeviceId, Offer, PairingId, PairingState, Response,
};
use std::{
    path::Path,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

mod addresses;
mod computer_fleet;
mod en_xa;
mod fleet;
mod hosts;
mod keyboard;
mod link;
mod nearby_code;
mod networks;
mod relays;
mod share_github;
mod ssh;

/// On, with relays decided (none), so the dialog goes straight to the QR;
/// `relays` covers asking while they are unset.
fn on() -> RemoteConfig {
    RemoteConfig {
        enabled: true,
        relays: Some(Vec::new()),
        ..RemoteConfig::default()
    }
}

fn offer() -> Offer {
    Offer {
        address_details: Default::default(),
        id: PairingId("p1".into()),
        url: "https://192.168.1.20:7443/pair#t=TOKEN&fp=5F:2A".into(),
        fingerprint: "5F:2A:C1:9E".into(),
        expires_in_ms: 60_000,
        addresses: vec![
            "https://192.168.1.20:7443".into(),
            "https://100.64.0.3:7443".into(),
        ],
    }
}

fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
}

/// The pairing window, its supervisor asking `send`, with remote control
/// on or off.
fn window(
    cx: &mut TestAppContext,
    enabled: bool,
    send: super::super::supervisor::Send,
) -> (Entity<PairingWindow>, &mut VisualTestContext) {
    window_with(cx, RemoteConfig { enabled, ..on() }, send, None)
}

/// [`window`] with these `[remote]` settings, preferring `address`.
fn window_with(
    cx: &mut TestAppContext,
    remote: RemoteConfig,
    send: super::super::supervisor::Send,
    address: Option<String>,
) -> (Entity<PairingWindow>, &mut VisualTestContext) {
    pairing_window(cx, remote, send, Start::Command(address))
}

fn pairing_window(
    cx: &mut TestAppContext,
    remote: RemoteConfig,
    send: super::super::supervisor::Send,
    start: Start,
) -> (Entity<PairingWindow>, &mut VisualTestContext) {
    cx.update(|cx| {
        cx.set_reduce_motion(true);
        Supervisor::fixture(cx, remote.clone(), send);
        // The ordinary command fixtures start with a running local daemon.
        // Desktop startup tests supply the service status themselves.
        if remote.enabled && matches!(start, Start::Command(_)) {
            Supervisor::set_health(
                cx,
                crate::remote::Health::Running(Box::new(relays::status(false))),
                None,
            );
        }
    });
    let config = Config {
        remote,
        ..Config::default()
    };
    cx.add_window_view(move |window, cx| {
        PairingWindow::new(
            WeakEntity::new_invalid(),
            config,
            Theme::default(),
            start,
            window,
            cx,
        )
    })
}

/// A main window whose supervisor asks `send`, for what opens the pairing
/// window and the remote dialogs that stay in the main window.
fn main_window(
    cx: &mut TestAppContext,
    enabled: bool,
    send: super::super::supervisor::Send,
) -> (Entity<SheprdWindow>, &mut VisualTestContext) {
    // The fixture's sidebar spinners would otherwise redraw the whole window
    // at every frame each `wait` steps the clock through.
    cx.update(|cx| cx.set_reduce_motion(true));
    let (view, cx) = cx.add_window_view(fixture_window);
    let config = RemoteConfig { enabled, ..on() };
    cx.update(|_, cx| Supervisor::fixture(cx, config.clone(), send));
    view.update(cx, |view, _| view.config.remote = config);
    (view, cx)
}

fn phase(view: &Entity<PairingWindow>, cx: &mut VisualTestContext) -> Phase {
    view.read_with(cx, |view, _| view.dialog.pairing.phase().clone())
}

/// Lets go of the test's own handle, so closing the window drops the
/// pairing, and says whether the window then let go of it too.
fn released(view: Entity<PairingWindow>) -> impl Fn() -> bool {
    let weak = view.downgrade();
    drop(view);
    move || weak.upgrade().is_none()
}

/// Lets the dialog's loop poll again.
fn wait(cx: &mut VisualTestContext) {
    cx.executor().advance_clock(Duration::from_secs(2));
    cx.run_until_parked();
}

fn unreachable(_: &Path, _: &Request) -> Result<Response, control::Error> {
    Err(control::Error::NoAnswer)
}

#[gpui::test]
fn a_command_cannot_turn_on_remote_control(cx: &mut TestAppContext) {
    let (view, cx) = window(cx, false, unreachable);
    cx.update(|window, cx| assert!(view.read(cx).focus.is_focused(window)));
    assert_eq!(phase(&view, cx), Phase::Off);
    draw(cx);
    assert!(cx.debug_bounds("remote-pair-settings").is_some());
    assert!(cx.debug_bounds("remote-pair-qr").is_none());
}

#[gpui::test]
fn an_unreachable_daemon_offers_to_try_again(cx: &mut TestAppContext) {
    let (view, cx) = window(cx, true, unreachable);
    cx.run_until_parked();
    assert!(matches!(phase(&view, cx), Phase::Failed { .. }));
    draw(cx);
    assert!(cx.debug_bounds("remote-pair-retry").is_some());
}

static PAIR_LOG: Mutex<Vec<Request>> = Mutex::new(Vec::new());
static CLAIMED: AtomicBool = AtomicBool::new(false);
static APPROVED: AtomicBool = AtomicBool::new(false);

fn pairing_daemon(_: &Path, request: &Request) -> Result<Response, control::Error> {
    PAIR_LOG.lock().unwrap().push(request.clone());
    Ok(match request {
        Request::Pair => Response::Offer(offer()),
        Request::Pairing { .. } if APPROVED.load(Ordering::SeqCst) => {
            Response::Pairing(PairingState::Approved {
                device: DeviceId("d1".into()),
            })
        }
        Request::Pairing { .. } if CLAIMED.load(Ordering::SeqCst) => {
            Response::Pairing(PairingState::Claimed {
                device_name: "Pixel\u{202e}".into(),
                code: "428913".into(),
                app: Some("https://other.example:8443".into()),
                ssh: false,
                fleet: None,
            })
        }
        Request::Pairing { .. } => Response::Pairing(PairingState::Waiting {
            expires_in_ms: 60_000,
            nearby_code: None,
        }),
        Request::Approve { allow: true, .. } => {
            APPROVED.store(true, Ordering::SeqCst);
            Response::Pairing(PairingState::Approved {
                device: DeviceId("d1".into()),
            })
        }
        _ => Response::Done,
    })
}

#[gpui::test]
fn a_phone_scans_claims_and_is_allowed(cx: &mut TestAppContext) {
    let (view, cx) = window(cx, true, pairing_daemon);
    cx.run_until_parked();
    assert!(matches!(phase(&view, cx), Phase::Showing { .. }));
    draw(cx);
    let qr = cx.debug_bounds("remote-pair-qr").unwrap();
    assert_eq!(qr.size.width, qr.size.height);
    assert!(cx.debug_bounds("remote-pair-countdown").is_some());
    assert!(cx.debug_bounds("remote-pair-fingerprint").is_some());
    // Someone without the app yet can find it from here.
    assert!(cx.debug_bounds("remote-pair-get-app").is_some());
    // Without a mouse, Enter opens the same page.
    cx.simulate_keystrokes("enter");
    assert_eq!(
        cx.opened_url().as_deref(),
        Some("https://sheprd.org/testflight/")
    );
    // The Android app's page has a link and a key of its own.
    let android = cx.debug_bounds("remote-pair-get-android-app").unwrap();
    cx.simulate_click(android.center(), Modifiers::default());
    assert_eq!(
        cx.opened_url().as_deref(),
        Some("https://sheprd.org/android/")
    );
    cx.simulate_keystrokes("enter a");
    assert_eq!(
        cx.opened_url().as_deref(),
        Some("https://sheprd.org/android/")
    );
    assert!(matches!(phase(&view, cx), Phase::Showing { .. }));
    CLAIMED.store(true, Ordering::SeqCst);
    wait(cx);
    let Phase::Claimed { code, .. } = phase(&view, cx) else {
        panic!("{:?}", phase(&view, cx));
    };
    assert_eq!(spaced(&code), "428 913");
    draw(cx);
    assert!(cx.debug_bounds("remote-pair-code").is_some());
    // Another computer's app asked, and the dialog names it.
    assert!(cx.debug_bounds("remote-pair-app").is_some());
    assert!(cx.debug_bounds("remote-pair-qr").is_none());
    assert!(cx.debug_bounds("remote-pair-allow").is_some());
    cx.simulate_keystrokes("tab enter");
    assert!(matches!(
        phase(&view, cx),
        Phase::Claimed { answer: None, .. }
    ));
    cx.simulate_keystrokes("f6");
    draw(cx);
    crate::sidebar::layout_tests::press_enter(cx);
    wait(cx);
    wait(cx);
    assert!(matches!(phase(&view, cx), Phase::Approved { .. }));
    // The device name is drawn without its direction override.
    draw(cx);
    assert!(cx.debug_bounds("remote-pair-done").is_some());
    let log = PAIR_LOG.lock().unwrap().clone();
    assert!(log.contains(&Request::Approve {
        id: PairingId("p1".into()),
        allow: true,
        code: "428913".into(),
        hosts: Vec::new(),
        declined: Vec::new(),
        share_github: true,
        fleet: None,
    }));
    // A finished pairing is not cancelled on close.
    let released = released(view);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(released());
    assert!(cx.windows().is_empty());
    let log = PAIR_LOG.lock().unwrap().clone();
    assert!(
        !log.iter()
            .any(|request| matches!(request, Request::CancelPairing { .. }))
    );
}

static CANCEL_LOG: Mutex<Vec<Request>> = Mutex::new(Vec::new());

fn cancel_daemon(_: &Path, request: &Request) -> Result<Response, control::Error> {
    CANCEL_LOG.lock().unwrap().push(request.clone());
    Ok(match request {
        Request::Pair => Response::Offer(offer()),
        Request::Pairing { .. } => Response::Pairing(PairingState::Waiting {
            expires_in_ms: 60_000,
            nearby_code: None,
        }),
        _ => Response::Done,
    })
}

#[gpui::test]
fn closing_the_window_cancels_its_pairing(cx: &mut TestAppContext) {
    let (view, cx) = window(cx, true, cancel_daemon);
    cx.run_until_parked();
    assert!(matches!(phase(&view, cx), Phase::Showing { .. }));
    draw(cx);
    let released = released(view);
    // As the title bar's close button does.
    cx.update(|window, _| window.remove_window());
    cx.run_until_parked();
    assert!(released());
    let log = CANCEL_LOG.lock().unwrap().clone();
    assert_eq!(
        log.last(),
        Some(&Request::CancelPairing {
            id: PairingId("p1".into())
        })
    );
}

#[gpui::test]
fn pairing_opens_one_window_beside_the_main_one(cx: &mut TestAppContext) {
    let (view, cx) = main_window(cx, false, unreachable);
    view.update(cx, |view, cx| view.open_remote_pairing(cx));
    cx.run_until_parked();
    assert!(cx.update(|_, cx| is_open(cx)));
    assert_eq!(cx.windows().len(), 2);
    // The main window holds no dialog, so it stays usable meanwhile.
    view.read_with(cx, |view, _| assert!(view.menu.page.is_none()));
    // Opening it again brings the same window forward.
    view.update(cx, |view, cx| view.open_remote_pairing(cx));
    cx.run_until_parked();
    assert_eq!(cx.windows().len(), 2);
}

#[gpui::test]
fn running_the_pair_command_from_a_script_leaves_remote_control_off(cx: &mut TestAppContext) {
    let (view, cx) = main_window(cx, false, unreachable);
    view.update_in(cx, |view, window, cx| {
        view.command_from_script(crate::controls::Command::RemotePair, window, cx);
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        let handle = cx.global::<PairingWindowHandle>().0.unwrap();
        handle
            .read_with(cx, |view, _| {
                assert_eq!(view.dialog.pairing.phase(), &Phase::Off);
                assert!(view.dialog.saved_setup.is_empty());
            })
            .unwrap();
    });
}

static REVOKED: Mutex<Vec<Request>> = Mutex::new(Vec::new());

fn revoking_daemon(_: &Path, request: &Request) -> Result<Response, control::Error> {
    REVOKED.lock().unwrap().push(request.clone());
    Ok(Response::Done)
}

fn pixel() -> Device {
    Device {
        id: DeviceId("d7".into()),
        name: "Pixel".into(),
        created_ms: 0,
        last_seen_ms: None,
        push: true,
        connected: true,
        via: None,
        hosts: Vec::new(),
        share_github: true,
    }
}

#[gpui::test]
fn revoking_asks_first_and_sends_only_on_confirm(cx: &mut TestAppContext) {
    let (view, cx) = main_window(cx, true, revoking_daemon);
    let asked =
        cx.update(|window, cx| view.update(cx, |view, cx| view.ask_to_revoke(pixel(), window, cx)));
    assert!(asked);
    view.read_with(cx, |view, _| {
        assert_eq!(view.menu.page, Some(Page::RevokeDevice));
        assert!(matches!(&view.menu.remote_revoke, Some(Revoke { device }) if device.id.0 == "d7"));
    });
    draw(cx);
    cx.update(|window, cx| {
        window.dispatch_event(
            PlatformInput::KeyDown(KeyDownEvent {
                keystroke: Keystroke::parse("enter").unwrap(),
                is_held: true,
                prefer_character_input: false,
            }),
            cx,
        );
    });
    cx.simulate_keystrokes("shift-enter");
    view.read_with(cx, |view, _| {
        assert_eq!(view.menu.page, Some(Page::RevokeDevice))
    });
    cx.simulate_keystrokes("escape");
    view.read_with(cx, |view, _| assert!(view.menu.page.is_none()));
    cx.run_until_parked();
    assert!(REVOKED.lock().unwrap().is_empty(), "cancel sends nothing");
    cx.update(|window, cx| view.update(cx, |view, cx| view.ask_to_revoke(pixel(), window, cx)));
    draw(cx);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    view.read_with(cx, |view, _| assert!(view.menu.page.is_none()));
    assert_eq!(
        *REVOKED.lock().unwrap(),
        [Request::Revoke {
            device: DeviceId("d7".into())
        }]
    );
}

#[test]
fn the_ring_runs_clockwise_from_twelve_for_its_share() {
    let full = arc((10., 10.), 5., 1., 48);
    assert_eq!(full.len(), 49);
    let (x, y) = full[0];
    assert!(
        (x - 10.).abs() < 1e-4 && (y - 5.).abs() < 1e-4,
        "starts at twelve"
    );
    let (x, y) = full[12];
    assert!(
        (x - 15.).abs() < 1e-4 && (y - 10.).abs() < 1e-4,
        "a quarter is at three"
    );
    let last = full[48];
    assert!(
        (last.0 - 10.).abs() < 1e-3 && (last.1 - 5.).abs() < 1e-3,
        "closes"
    );
    let quarter = arc((0., 0.), 1., 0.25, 48);
    assert_eq!(quarter.len(), 13);
    let end = quarter[12];
    assert!((end.0 - 1.).abs() < 1e-4 && end.1.abs() < 1e-4);
    // A sliver still draws a segment; nothing left draws nothing.
    assert_eq!(arc((0., 0.), 1., 0.001, 48).len(), 2);
    for empty in [0., -1., f32::NAN] {
        assert!(arc((0., 0.), 1., empty, 48).is_empty());
    }
    assert!(arc((0., 0.), 0., 1., 48).is_empty());
    assert_eq!(arc((0., 0.), 1., 7., 48).len(), 49, "clamped to a turn");
}

#[test]
fn addresses_drop_their_scheme_and_unsafe_text() {
    assert_eq!(
        addresses(&[
            "https://192.168.1.20:7443".into(),
            "https://100.64.0.3:7443\u{202e}".into(),
        ]),
        "192.168.1.20:7443 \u{b7} 100.64.0.3:7443"
    );
    assert_eq!(name("  "), "A device");
    assert_eq!(name("Pixel\u{202e}"), "Pixel");
}
