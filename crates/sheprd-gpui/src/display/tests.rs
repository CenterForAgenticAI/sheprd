#![allow(clippy::expect_used)]

use super::{actions, discovery, live, stream};
use crate::{chat::Route, machine::live::ActionKind};
use sheprd_chat_protocol::screen::{AndroidTransport, DisplayDescriptor, DisplayKind};

#[test]
fn parses_adb_tap_and_redacts_typed_text_secrets() {
    let tap = actions::parse_command_text(7, "adb -s R3CT10ABCDE shell input tap 540 1200")
        .expect("parse tap");
    assert_eq!(tap.entry_seq, 7);
    assert_eq!(tap.serial.as_deref(), Some("R3CT10ABCDE"));
    assert_eq!(
        tap.kind,
        ActionKind::Click {
            x: 540,
            y: 1200,
            count: 1
        }
    );
    assert_eq!(tap.label, "Tapping (540, 1200)");
    assert!(tap.prefers_android);

    // Typed text must NEVER leak into the floating action pill.
    let typed = actions::parse_command_text(
        8,
        "adb -s emulator-5554 shell input text SuperSecretPassword123!",
    )
    .expect("parse text");
    assert_eq!(typed.kind, ActionKind::Type);
    assert_eq!(typed.label, "Typing text");
    assert!(!typed.label.contains("SuperSecret"));

    // Option-injection serial is ignored.
    let bad = actions::parse_command_text(9, "adb -s -evil install app.apk").expect("parse");
    assert_eq!(bad.serial, None);
    assert_eq!(bad.label, "Installing app");
}

#[test]
fn local_discovery_keeps_only_android_devices_and_remote_keeps_both() {
    let list = vec![
        DisplayDescriptor {
            id: "host".into(),
            kind: DisplayKind::HostDisplay,
            label: "Mac Display".into(),
            state: "ready".into(),
            online: true,
            serial: None,
            model: Some("macOS".into()),
            transport: None,
            width: None,
            height: None,
        },
        DisplayDescriptor {
            id: "android:emulator-5554".into(),
            kind: DisplayKind::AndroidDevice,
            label: "Pixel 9".into(),
            state: "device".into(),
            online: true,
            serial: Some("emulator-5554".into()),
            model: Some("Pixel 9".into()),
            transport: Some(AndroidTransport::Emulator),
            width: None,
            height: None,
        },
    ];
    let local_only = discovery::filter_for_locality(list.clone(), true);
    assert_eq!(local_only.len(), 1);
    assert_eq!(local_only[0].id, "android:emulator-5554");

    let remote_all = discovery::filter_for_locality(list, false);
    assert_eq!(remote_all.len(), 2);
}

#[test]
fn picks_serial_named_by_adb_action_over_other_displays() {
    let list = vec![
        DisplayDescriptor {
            id: "host".into(),
            kind: DisplayKind::HostDisplay,
            label: "Host Display".into(),
            state: "ready".into(),
            online: true,
            serial: None,
            model: None,
            transport: None,
            width: None,
            height: None,
        },
        DisplayDescriptor {
            id: "android:R3CT10ABCDE".into(),
            kind: DisplayKind::AndroidDevice,
            label: "Pixel 9 Pro".into(),
            state: "device".into(),
            online: true,
            serial: Some("R3CT10ABCDE".into()),
            model: None,
            transport: Some(AndroidTransport::Usb),
            width: None,
            height: None,
        },
    ];
    let act = actions::parse_command_text(1, "adb -s R3CT10ABCDE shell am start com.app/.Main");
    let picked = live::pick_default_display(&list, act.as_ref()).expect("picked");
    assert_eq!(picked.id, "android:R3CT10ABCDE");
}

#[test]
fn enforces_stricter_stream_cap_on_relay_ssh_hosts() {
    assert_eq!(
        stream::stream_cap_for_route(&Route::Ssh("dev@box".into())),
        stream::MAX_DIRECT_SSH_STREAMS
    );
    assert_eq!(stream::stream_cap_for_route(&Route::Local), 4);
}
