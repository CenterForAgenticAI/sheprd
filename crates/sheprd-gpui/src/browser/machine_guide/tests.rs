use super::*;

#[test]
fn non_macos_guide_copy_never_mentions_macos_installer_or_permissions() {
    for guest_os in [GuestOs::Linux, GuestOs::Windows, GuestOs::Custom] {
        for &step in Step::listed(guest_os) {
            let copy = words(step, guest_os);
            let combined = format!(
                "{} {} {} {}",
                copy.title,
                copy.detail,
                copy.waiting.unwrap_or_default(),
                copy.done
            );
            assert!(
                !combined.contains("Setup Assistant")
                    && !combined.contains("Install Sheprd Agent.pkg")
                    && !combined.contains("System Settings")
                    && !combined.contains("macOS"),
                "guest {guest_os:?} step {step:?} leaked macOS copy: {combined}"
            );
        }
    }
}
