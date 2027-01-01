#![allow(clippy::unwrap_used)]
use super::{Event, Found, NearbySetup, Page, Step};
use crate::{SheprdWindow, sidebar::layout_tests::fixture_window};
use gpui::{Context, TestAppContext, VisualTestContext};
use sheprd_remote_control::control::desktop::PairOutput;

const STUDIO: &str = "1A2B3C4D-5E6F-7081-92A3-B4C5D6E7F809";

/// The page as it opens, scanning with no helper behind it.
pub(super) fn open(view: &mut SheprdWindow, cx: &mut Context<SheprdWindow>) {
    let link = super::link::input(view, cx);
    let fingerprint = super::fingerprint_input(view, cx);
    view.menu.add.nearby_setup = Some(NearbySetup {
        discovery_id: super::next_attempt(),
        attempt: super::next_attempt(),
        found: Vec::new(),
        remote_hosts: Vec::new(),
        remote_searching: 0,
        discovery_cancel: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
        enroll_cancel: None,
        _remote_tasks: Vec::new(),
        error: None,
        pairing: None,
        radio: None,
        scanner: None,
        link,
        fingerprint,
        step: Step::Looking,
        _poll: None,
    });
    view.menu.add.page = Some(Page::AddNearby);
}

pub(super) fn setup(view: &SheprdWindow) -> &NearbySetup {
    view.menu.add.nearby_setup.as_ref().unwrap()
}

fn found(peripheral: &str, name: &str) -> Event {
    Event::Found {
        peripheral: peripheral.into(),
        name: name.into(),
    }
}

fn studio() -> Found {
    Found {
        peripheral: STUDIO.into(),
        name: "Studio".into(),
    }
}

pub(super) fn window(
    cx: &mut TestAppContext,
) -> (gpui::Entity<SheprdWindow>, &mut VisualTestContext) {
    let (view, cx) = cx.add_window_view(fixture_window);
    view.update_in(cx, |view, _, cx| open(view, cx));
    (view, cx)
}

#[gpui::test]
fn computers_found_are_listed_once_and_counted_for_the_rail(cx: &mut TestAppContext) {
    let (view, cx) = window(cx);
    view.update_in(cx, |view, _, cx: &mut Context<SheprdWindow>| {
        view.nearby_event(found(STUDIO, "Studio"), cx);
        view.nearby_event(found(STUDIO, "Studio"), cx);
        view.nearby_event(found("00000000-0000-0000-0000-000000000001", "Laptop"), cx);
        assert_eq!(setup(view).found(), 2);
        // A computer that leaves Bluetooth range leaves the list.
        view.nearby_event(
            Event::PeripheralDisconnected {
                peripheral: STUDIO.into(),
            },
            cx,
        );
        assert_eq!(
            setup(view).found,
            [Found {
                peripheral: "00000000-0000-0000-0000-000000000001".into(),
                name: "Laptop".into(),
            }]
        );
    });
}

#[gpui::test]
fn picking_a_computer_connects_and_losing_it_before_the_code_stops(cx: &mut TestAppContext) {
    let (view, cx) = window(cx);
    view.update_in(cx, |view, _, cx| {
        view.nearby_event(found(STUDIO, "Studio"), cx);
        view.pair_nearby(STUDIO, cx);
        assert_eq!(setup(view).step, Step::Connecting(studio()));
        // Another computer's readiness is not this one's.
        view.nearby_event(
            Event::Connected {
                peripheral: "00000000-0000-0000-0000-000000000001".into(),
            },
            cx,
        );
        assert_eq!(setup(view).step, Step::Connecting(studio()));
        view.nearby_event(
            Event::PeripheralDisconnected {
                peripheral: STUDIO.into(),
            },
            cx,
        );
        assert_eq!(setup(view).step, Step::Looking);
        assert!(setup(view).error.as_deref().unwrap().contains("Studio"));
    });
}

#[gpui::test]
fn the_code_shows_and_bluetooth_may_go_once_it_does(cx: &mut TestAppContext) {
    let (view, cx) = window(cx);
    view.update_in(cx, |view, _, cx| {
        view.nearby_event(found(STUDIO, "Studio"), cx);
        view.pair_nearby(STUDIO, cx);
        view.menu.add.nearby_setup.as_mut().unwrap().step = Step::Exchanging(studio());
        view.nearby_output(
            PairOutput::Code {
                code: "428913".into(),
                computer: "Studio Mac".into(),
                fleet: None,
                pairing: "p".into(),
            },
            cx,
        );
        let showing = |claimed| Step::Code {
            computer: Found {
                peripheral: STUDIO.into(),
                name: "Studio Mac".into(),
            },
            code: "428913".into(),
            claimed,
        };
        assert_eq!(setup(view).step, showing(false));
        view.nearby_output(PairOutput::Claimed { code: None }, cx);
        assert_eq!(setup(view).step, showing(true));
        // The claim goes through the relays: Bluetooth leaving is fine now.
        view.nearby_event(
            Event::PeripheralDisconnected {
                peripheral: STUDIO.into(),
            },
            cx,
        );
        assert_eq!(setup(view).step, showing(true));
        assert_eq!(setup(view).error, None);
    });
}

#[gpui::test]
fn a_failed_pairing_says_why_and_lists_again(cx: &mut TestAppContext) {
    let (view, cx) = window(cx);
    view.update_in(cx, |view, _, cx| {
        view.nearby_event(found(STUDIO, "Studio"), cx);
        view.pair_nearby(STUDIO, cx);
        view.nearby_output(
            PairOutput::Failed {
                message: "the other computer's user did not allow it".into(),
            },
            cx,
        );
        assert_eq!(setup(view).step, Step::Looking);
        assert!(
            setup(view)
                .error
                .as_deref()
                .unwrap()
                .contains("did not allow it")
        );
    });
}

#[gpui::test]
fn escape_cancels_a_pairing_before_closing_the_page(cx: &mut TestAppContext) {
    let (view, cx) = window(cx);
    view.update_in(cx, |view, window, cx| {
        view.nearby_event(found(STUDIO, "Studio"), cx);
        view.pair_nearby(STUDIO, cx);
        let escape = gpui::KeyDownEvent {
            keystroke: gpui::Keystroke {
                modifiers: gpui::Modifiers::default(),
                key: "escape".into(),
                key_char: None,
            },
            is_held: false,
            prefer_character_input: false,
        };
        view.add_nearby_key(&escape, window, cx);
        assert_eq!(setup(view).step, Step::Looking);
        assert_eq!(view.menu.add.page, Some(Page::AddNearby));
    });
}

#[gpui::test]
fn each_pick_and_cancel_starts_a_new_attempt(cx: &mut TestAppContext) {
    let (view, cx) = window(cx);
    view.update_in(cx, |view, _, cx| {
        view.nearby_event(found(STUDIO, "Studio"), cx);
        view.pair_nearby(STUDIO, cx);
        let picked = setup(view).attempt;
        view.stop_nearby_pairing(cx);
        let cancelled = setup(view).attempt;
        view.pair_nearby(STUDIO, cx);
        // A save or a child started for an earlier attempt finds another
        // number and leaves this one alone.
        assert!(picked < cancelled && cancelled < setup(view).attempt);
        assert_eq!(setup(view).step, Step::Connecting(studio()));
    });
}

#[test]
fn a_reopened_page_never_reuses_an_attempt() {
    // A page closed with a save under way and opened again draws a new
    // number, so the old save's answer finds no match.
    let closed = super::next_attempt();
    let reopened = super::next_attempt();
    assert_ne!(closed, reopened);
}

#[gpui::test]
fn remote_hosts_count_for_the_rail_and_render_and_cancel_enrolling(cx: &mut TestAppContext) {
    let (view, main) = window(cx);
    view.update_in(main, |view, window, cx| {
        view.show_add_device(Page::AddNearby, window, cx);
    });
    let cx = crate::menu::devices::add_device_test_window(&view, main);
    view.update_in(cx, |view, _, cx| {
        let setup = view.menu.add.nearby_setup.as_mut().unwrap();
        setup.remote_hosts.push(super::hosts::DiscoveredHost {
            via_id: "ssh:m4max".into(),
            via_label: "m4max".into(),
            via_target: sheprd_client::ConnectTarget::Ssh {
                target: "penso@m4max".into(),
                session: "default".into(),
            },
            profile_id: "0123456789abcdef0123456789abcdef".into(),
            label: "studio".into(),
            target: "penso@studio".into(),
            session: "default".into(),
        });
        assert_eq!(setup.found(), 1);
        view.nearby_event(found(STUDIO, "Studio BT"), cx);
        assert_eq!(super::tests::setup(view).found(), 2);
        cx.notify();
    });
    cx.run_until_parked();
    cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
    assert!(cx.debug_bounds("nearby-setup-remote-hosts").is_some());
    assert!(cx.debug_bounds("nearby-remote-host-0").is_some());

    // Pressing Escape during Step::Enrolling cancels and returns to Step::Looking.
    view.update_in(cx, |view, window, cx| {
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let setup = view.menu.add.nearby_setup.as_mut().unwrap();
        setup.enroll_cancel = Some(std::sync::Arc::clone(&cancel));
        setup.step = Step::Enrolling {
            computer: "studio".into(),
            via: "m4max".into(),
        };
        let escape = gpui::KeyDownEvent {
            keystroke: gpui::Keystroke {
                modifiers: gpui::Modifiers::default(),
                key: "escape".into(),
                key_char: None,
            },
            is_held: false,
            prefer_character_input: false,
        };
        view.add_nearby_key(&escape, window, cx);
        assert!(cancel.load(std::sync::atomic::Ordering::Acquire));
        assert_eq!(super::tests::setup(view).step, Step::Looking);
        assert_eq!(view.menu.add.page, Some(Page::AddNearby));
    });
}

#[gpui::test]
fn stale_discovery_callbacks_do_not_modify_reopened_dialog(cx: &mut TestAppContext) {
    let (view, cx) = window(cx);
    let known = super::hosts::KnownLocal::from_endpoints("macbook", []);
    let discovered = |label: &str, target: &str| super::hosts::DiscoveredHost {
        via_id: "ssh:m4max".into(),
        via_label: "m4max".into(),
        via_target: sheprd_client::ConnectTarget::Ssh {
            target: "penso@m4max".into(),
            session: "default".into(),
        },
        profile_id: "0123456789abcdef0123456789abcdef".into(),
        label: label.into(),
        target: target.into(),
        session: "default".into(),
    };
    view.update_in(cx, |view, _, cx| {
        let old_discovery = setup(view).discovery_id;
        // Reopen the dialog with a fresh discovery_id and 2 peers searching.
        open(view, cx);
        let new_discovery = setup(view).discovery_id;
        assert_ne!(old_discovery, new_discovery);
        view.menu
            .add
            .nearby_setup
            .as_mut()
            .unwrap()
            .remote_searching = 2;

        // Stale callback from the closed dialog must be ignored.
        view.apply_remote_hosts(
            old_discovery,
            &known,
            vec![discovered("Stale", "penso@stale.example.com")],
            cx,
        );
        assert_eq!(setup(view).remote_searching, 2);
        assert!(setup(view).remote_hosts.is_empty());

        // Advancing `attempt` (e.g. picking/cancelling a Bluetooth pair) keeps
        // the current opening's discovery active.
        view.stop_nearby_pairing(cx);
        view.apply_remote_hosts(
            new_discovery,
            &known,
            vec![discovered("Studio", "penso@studio.local")],
            cx,
        );
        assert_eq!(setup(view).remote_searching, 1);
        assert_eq!(setup(view).remote_hosts.len(), 1);
        assert_eq!(setup(view).remote_hosts[0].label, "Studio");
    });
}

#[gpui::test]
fn confirm_host_key_step_requires_explicit_click_and_cancels_on_escape(cx: &mut TestAppContext) {
    let (view, cx) = window(cx);
    let pending = super::hosts::PendingInspection {
        host: super::hosts::DiscoveredHost {
            via_id: "ssh:m4max".into(),
            via_label: "m4max".into(),
            via_target: sheprd_client::ConnectTarget::Ssh {
                target: "penso@m4max".into(),
                session: "default".into(),
            },
            profile_id: "0123456789abcdef0123456789abcdef".into(),
            label: "Studio".into(),
            target: "penso@studio.local".into(),
            session: "default".into(),
        },
        computer: "Studio".into(),
        user: "penso".into(),
        host_keys: vec!["ssh-ed25519 AAAA".into()],
        fingerprints: vec![super::hosts::HostKeyFingerprint {
            kind: "ED25519".into(),
            fingerprint: "SHA256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA".into(),
            host_file: "/etc/ssh/ssh_host_ed25519_key.pub".into(),
        }],
        service: super::hosts::EnrollService::Daemon,
    };
    view.update_in(cx, |view, window, cx| {
        view.menu.add.nearby_setup.as_mut().unwrap().step = Step::ConfirmHostKey(Box::new(pending));
        // Clicking Trust and add without a matching pasted fingerprint must be
        // refused and stay on ConfirmHostKey without starting enrollment.
        view.confirm_remote_host(cx);
        assert!(matches!(setup(view).step, Step::ConfirmHostKey(_)));
        assert!(setup(view).error.is_some());

        // A wrong pasted fingerprint is also refused.
        let fp = setup(view).fingerprint.clone();
        fp.update(cx, |input, cx| {
            input.set_text_at("SHA256:BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB", 0, cx);
        });
        view.confirm_remote_host(cx);
        assert!(matches!(setup(view).step, Step::ConfirmHostKey(_)));
        assert!(setup(view).error.is_some());

        // Enter also requires the matching out-of-band fingerprint.
        let enter = gpui::KeyDownEvent {
            keystroke: gpui::Keystroke {
                modifiers: gpui::Modifiers::default(),
                key: "enter".into(),
                key_char: None,
            },
            is_held: false,
            prefer_character_input: false,
        };
        view.add_nearby_key(&enter, window, cx);
        assert!(matches!(setup(view).step, Step::ConfirmHostKey(_)));

        // Pressing Escape cancels cleanly back to Looking without saving.
        let escape = gpui::KeyDownEvent {
            keystroke: gpui::Keystroke {
                modifiers: gpui::Modifiers::default(),
                key: "escape".into(),
                key_char: None,
            },
            is_held: false,
            prefer_character_input: false,
        };
        view.add_nearby_key(&escape, window, cx);
        assert_eq!(setup(view).step, Step::Looking);
        assert_eq!(view.menu.add.page, Some(Page::AddNearby));
    });
}

#[gpui::test]
fn the_computer_shortcut_scans_and_one_click_connects_only_the_selected_peer(
    cx: &mut TestAppContext,
) {
    use crate::remote::nearby;
    if !nearby::SCANS {
        return;
    }
    let lines = cx.update(nearby::Station::fixture);
    let (view, cx) = cx.add_window_view(fixture_window);
    view.update_in(cx, |view, window, cx| {
        view.endpoints[0].connection.target = sheprd_client::ConnectTarget::Session {
            name: "default".into(),
            development: false,
        };
        assert!(view.open_computer_pairing(false, window, cx));
        assert!(view.menu.add.device_setup.is_none());
        assert_eq!(lines.try_recv().unwrap(), nearby::scan(true));
        view.nearby_event(found("00000000-0000-0000-0000-000000000001", "Laptop"), cx);
        view.nearby_event(found(STUDIO, "Studio"), cx);
        assert_eq!(setup(view).step, Step::Looking);
        assert!(lines.try_recv().is_err());
    });
    let add = crate::menu::devices::add_device_test_window(&view, cx);
    let row = add.debug_bounds("nearby-computer-1").unwrap();
    add.simulate_click(row.center(), gpui::Modifiers::none());
    assert_eq!(lines.try_recv().unwrap(), nearby::connect(STUDIO));
    view.update_in(cx, |view, window, cx| {
        assert!(view.open_computer_pairing(false, window, cx));
        assert_eq!(setup(view).step, Step::Connecting(studio()));
        assert!(lines.try_recv().is_err());
    });
}

#[gpui::test]
fn reopening_nearby_keeps_a_supplied_link_and_its_confirmation(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(fixture_window);
    view.update_in(cx, |view, window, cx| {
        view.endpoints[0].connection.target = sheprd_client::ConnectTarget::Session {
            name: "default".into(),
            development: false,
        };
        assert!(view.open_computer_pairing(false, window, cx));
        let attempt = setup(view).attempt;
        let input = setup(view).link.clone();
        input.update(cx, |input, cx| input.set_text_at("sheprd-pair:abc", 0, cx));
        assert!(!view.menu.add.opened_without_user_gesture);
        view.command_from_script(crate::controls::Command::PairComputer, window, cx);
        assert!(view.menu.add.opened_without_user_gesture);
        assert!(view.open_computer_pairing(false, window, cx));
        assert_eq!(setup(view).attempt, attempt);
        assert_eq!(setup(view).link.read(cx).text(), "sheprd-pair:abc");
        assert!(view.menu.add.opened_without_user_gesture);
        assert_eq!(setup(view).step, Step::Looking);
    });
}
