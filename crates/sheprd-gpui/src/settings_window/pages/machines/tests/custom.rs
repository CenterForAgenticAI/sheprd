use super::*;
use crate::machine::metadata::{AgentTransport, GuestArch, GuestMetadata};
use std::path::PathBuf;

fn custom_listing(name: &str, iso: Option<&str>, disk_bytes: u64) -> Listing {
    Listing {
        name: Name::try_from(name.to_owned()).unwrap(),
        guest: GuestMetadata::custom_kvm(GuestArch::X86_64, AgentTransport::VirtioSerial),
        settings: Settings::default(),
        saved: false,
        ready: false,
        disk_bytes,
        custom_iso: iso.map(PathBuf::from),
    }
}

#[gpui::test]
fn custom_qemu_card_shows_iso_and_config_controls_and_hides_eject_when_none(
    cx: &mut TestAppContext,
) {
    let (_view, cx) = page(
        cx,
        vec![
            custom_listing("custom-empty", None, 0),
            custom_listing("custom-with-iso", Some("/tmp/ubuntu-24.04.iso"), 0),
            listing("standard", false),
        ],
        None,
    );

    // Custom QEMU without ISO: Attach ISO, Open folder, Edit qemu.json; no Eject ISO.
    for selector in [
        "machine-custom-empty-attach-iso",
        "machine-custom-empty-open-folder",
        "machine-custom-empty-edit-config",
    ] {
        assert!(cx.debug_bounds(selector).is_some(), "{selector}");
    }
    assert!(cx.debug_bounds("machine-custom-empty-eject-iso").is_none());

    // Custom QEMU with ISO attached: also shows Eject ISO.
    for selector in [
        "machine-custom-with-iso-attach-iso",
        "machine-custom-with-iso-eject-iso",
        "machine-custom-with-iso-open-folder",
        "machine-custom-with-iso-edit-config",
    ] {
        assert!(cx.debug_bounds(selector).is_some(), "{selector}");
    }

    // Non-Custom machine card must not show Custom QEMU controls.
    for selector in [
        "machine-standard-attach-iso",
        "machine-standard-eject-iso",
        "machine-standard-open-folder",
        "machine-standard-edit-config",
    ] {
        assert!(cx.debug_bounds(selector).is_none(), "{selector}");
    }
}
