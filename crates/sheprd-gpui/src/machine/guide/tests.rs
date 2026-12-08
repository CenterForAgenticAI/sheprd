use super::*;

#[test]
fn signing_in_comes_first_and_the_user_says_when() {
    assert_eq!(Step::of(false, None, false), Step::SignIn);
    assert_eq!(Step::of(true, None, false), Step::Install);
}

#[test]
fn the_agents_answer_settles_the_permissions_in_order() {
    assert_eq!(
        Step::of(true, Some((false, false)), false),
        Step::Accessibility
    );
    assert_eq!(
        Step::of(true, Some((false, true)), false),
        Step::Accessibility
    );
    assert_eq!(
        Step::of(true, Some((true, false)), false),
        Step::ScreenRecording
    );
    assert_eq!(Step::of(true, Some((true, true)), false), Step::Save);
}

#[test]
fn an_image_kept_ends_the_guide() {
    assert_eq!(Step::of(true, Some((true, true)), true), Step::Ready);
}

#[test]
fn the_listed_steps_come_in_order_and_ready_is_past_them() {
    for guest_os in [
        GuestOs::Macos,
        GuestOs::Linux,
        GuestOs::Windows,
        GuestOs::Custom,
    ] {
        let listed = Step::listed(guest_os);
        assert!(listed.windows(2).all(|pair| pair[0] < pair[1]));
        assert!(listed.iter().all(|step| *step < Step::Ready));
    }
    assert_eq!(Step::listed(GuestOs::Macos).len(), 5);
    for guest_os in [GuestOs::Linux, GuestOs::Windows, GuestOs::Custom] {
        let listed = Step::listed(guest_os);
        assert_eq!(listed, &[Step::SignIn, Step::Install, Step::Save]);
    }
}

#[test]
fn non_macos_guests_skip_macos_permission_steps() {
    for guest_os in [GuestOs::Linux, GuestOs::Windows, GuestOs::Custom] {
        assert_eq!(Step::of_for(guest_os, false, None, false), Step::SignIn);
        assert_eq!(Step::of_for(guest_os, true, None, false), Step::Install);
        assert_eq!(
            Step::of_for(guest_os, true, Some((false, false)), false),
            Step::Install
        );
        assert_eq!(
            Step::of_for(guest_os, true, Some((true, false)), false),
            Step::Install
        );
        assert_eq!(
            Step::of_for(guest_os, true, Some((true, true)), false),
            Step::Save
        );
        assert_eq!(
            Step::of_for(guest_os, true, Some((true, true)), true),
            Step::Ready
        );
    }
}

#[test]
fn hello_permissions_accepts_legacy_macos_and_capability_agents() {
    use sheprd_control_protocol::protocol::tabs::AgentCapabilities;

    let legacy = agent::Hello {
        version: 1,
        width: 1920,
        height: 1080,
        scale: 2.0,
        accessibility: true,
        screen_recording: false,
        capabilities: None,
    };
    assert_eq!(hello_permissions(&legacy), (true, false));

    let capability_ready = agent::Hello {
        version: 2,
        width: 1280,
        height: 800,
        scale: 1.0,
        accessibility: false,
        screen_recording: false,
        capabilities: Some(AgentCapabilities {
            exec: true,
            screenshot: true,
            pointer: true,
            keyboard: true,
            text: true,
            desktop_ready: true,
        }),
    };
    assert_eq!(hello_permissions(&capability_ready), (true, true));

    let capability_not_ready = agent::Hello {
        capabilities: Some(AgentCapabilities {
            exec: true,
            screenshot: true,
            pointer: true,
            keyboard: true,
            text: true,
            desktop_ready: false,
        }),
        ..capability_ready
    };
    assert_eq!(hello_permissions(&capability_not_ready), (false, false));
}

mod forget;
mod quiet;
