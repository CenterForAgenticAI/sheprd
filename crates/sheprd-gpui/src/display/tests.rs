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

#[test]
fn explicit_target_never_silently_opens_another_device() {
    let available = vec![
        DisplayDescriptor {
            id: "host".into(),
            kind: DisplayKind::HostDisplay,
            label: "Host Display".into(),
            state: "ready".into(),
            online: true,
            serial: None,
            model: Some("Linux".into()),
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
    let remote = Route::Ssh("dev@box".into());
    // `host:2` must stay `host:2` rather than falling back to the online Android device.
    let multi = live::resolve_explicit_descriptor(&remote, "host:2", &available, true);
    assert_eq!(multi.id, "host:2");
    assert_eq!(multi.kind, DisplayKind::HostDisplay);
    assert!(multi.online);

    // An explicitly requested missing Android serial reports unavailable, never switches targets.
    let missing =
        live::resolve_explicit_descriptor(&remote, "android:missing-123", &available, true);
    assert_eq!(missing.id, "android:missing-123");
    assert!(!missing.online);
    assert_eq!(missing.state, "unavailable");

    // Local `host` mirroring is refused rather than opening an Android device.
    let local_host =
        live::resolve_explicit_descriptor(&Route::Local, "host", &available[1..], true);
    assert_eq!(local_host.id, "host");
    assert!(!local_host.online);
}

#[test]
fn inventory_membership_prunes_unplugged_android_and_keeps_host_subdisplays() {
    let host_only = vec![DisplayDescriptor {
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
    }];
    assert!(live::target_present_in_inventory("host", &host_only));
    assert!(live::target_present_in_inventory("host:2", &host_only));
    assert!(!live::target_present_in_inventory(
        "android:emulator-5554",
        &host_only
    ));
}

#[cfg(unix)]
#[test]
fn bounded_command_enforces_stdout_cap_and_wall_timeout() {
    use std::time::Duration;

    let mut noisy = sheprd_client::new_command("/bin/sh");
    noisy.args(["-c", "dd if=/dev/zero bs=1024 count=64 2>/dev/null"]);
    let err = discovery::run_bounded_command(noisy, 1024, Duration::from_secs(5))
        .expect_err("must reject output over cap");
    assert!(
        matches!(err, sheprd_client::Error::ScriptOutputLimit),
        "expected ScriptOutputLimit, got {err:?}"
    );

    let mut stalled = sheprd_client::new_command("/bin/sh");
    stalled.args(["-c", "sleep 10"]);
    let err = discovery::run_bounded_command(stalled, 1024, Duration::from_millis(200))
        .expect_err("must abort stalled command");
    assert!(
        matches!(
            err,
            sheprd_client::Error::ScriptCancelled | sheprd_client::Error::ScriptTimeout
        ),
        "expected timeout/cancel, got {err:?}"
    );
}

#[test]
fn portrait_display_transcode_scales_longest_edge_for_eco() {
    use image::{ImageFormat, RgbImage, codecs::jpeg::JpegEncoder};

    // Simulate a 1080x2400 Android screen streamed at desktop preview size 432x960.
    let img = RgbImage::new(432, 960);
    let mut src_jpeg = Vec::new();
    JpegEncoder::new_with_quality(&mut src_jpeg, 75)
        .encode_image(&img)
        .expect("encode source jpeg");

    let eco = crate::machine::remote::frame::transcode_jpeg_longest_edge(
        &src_jpeg,
        (1080, 2400),
        "frame-1",
        480,
        45,
        None,
    )
    .expect("transcode portrait eco");
    assert_eq!(eco.width, 1080);
    assert_eq!(eco.height, 2400);
    assert_eq!(eco.hash, "frame-1-480-45");

    let out_bytes = eco.jpeg.expect("eco jpeg bytes");
    let decoded = image::load_from_memory_with_format(&out_bytes, ImageFormat::Jpeg)
        .expect("decode transcoded jpeg");
    assert_eq!(decoded.width(), 216);
    assert_eq!(decoded.height(), 480);
}
