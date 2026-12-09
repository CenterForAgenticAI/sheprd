//! Pausing and resuming every saved remote host at once from the sidebar
//! heading (leaving Local connected).

use super::layout_tests::{SidebarFixture, fixture_window, full_draw};
use crate::SheprdWindow;
use gpui::{AppContext as _, Entity, Modifiers, Pixels, VisualTestContext, px, size};
use sheprd_client::ConnectTarget;

const REMOTE_A: &str = "ssh:0123456789abcdef0123456789abcdef";
const REMOTE_B: &str = "ssh:fedcba9876543210fedcba9876543210";

fn saved_remote(
    id: &str,
    label: &str,
    enabled: bool,
    view: &SheprdWindow,
) -> crate::endpoint::Endpoint {
    let mut endpoint = crate::endpoint::Endpoint::new(
        id.into(),
        label.into(),
        ConnectTarget::Ssh {
            target: format!("dev@{label}"),
            session: "default".into(),
        },
        enabled,
    );
    endpoint.live.snapshot = view.live.snapshot.clone();
    endpoint
}

fn pause_window<'a>(
    cx: &'a mut gpui::TestAppContext,
    remotes: &[(&str, bool)],
) -> (Entity<SheprdWindow>, &'a mut VisualTestContext) {
    let (fixture, cx) = cx.add_window_view(|window, cx| {
        crate::bind_keys(cx);
        let view = cx.new(|cx| fixture_window(window, cx));
        cx.observe(&view, |_, _, cx| cx.notify()).detach();
        SidebarFixture(view)
    });
    let view = cx.update(|_, cx| fixture.read(cx).0.clone());
    cx.update(|_, cx| {
        view.update(cx, |view, _| {
            view.endpoints[0].connection.target = ConnectTarget::Local;
            view.endpoints[0].collapsed = true;
            for &(id, enabled) in remotes {
                let mut endpoint = saved_remote(id, id, enabled, view);
                endpoint.collapsed = true;
                view.endpoints.push(endpoint);
            }
        })
    });
    cx.simulate_resize(size(px(800.), px(600.)));
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
    (view, cx)
}

/// Clicks `at` without parking the executor, so queued `herdr machine`
/// background writes stay pending instead of touching a catalog on disk.
fn click_without_parking(cx: &mut VisualTestContext, at: gpui::Point<Pixels>) {
    cx.update(|window, cx| {
        window.dispatch_event(
            gpui::PlatformInput::MouseDown(gpui::MouseDownEvent {
                button: gpui::MouseButton::Left,
                position: at,
                modifiers: Modifiers::default(),
                click_count: 1,
                first_mouse: false,
            }),
            cx,
        );
        window.dispatch_event(
            gpui::PlatformInput::MouseUp(gpui::MouseUpEvent {
                button: gpui::MouseButton::Left,
                position: at,
                modifiers: Modifiers::default(),
                click_count: 1,
            }),
            cx,
        );
    });
}

#[gpui::test]
fn only_local_offers_no_pause_remote_button(cx: &mut gpui::TestAppContext) {
    let (_, cx) = pause_window(cx, &[]);
    assert!(cx.debug_bounds("sidebar-pause-remote").is_none());
}

#[gpui::test]
fn heading_button_pauses_all_but_local_then_resumes_them(cx: &mut gpui::TestAppContext) {
    let (view, cx) = pause_window(cx, &[(REMOTE_A, true), (REMOTE_B, true)]);
    let fold = cx.debug_bounds("sidebar-fold-hosts").unwrap();
    let pause = cx.debug_bounds("sidebar-pause-remote").unwrap();
    assert!(
        fold.right() <= pause.left(),
        "pause button follows fold button"
    );

    click_without_parking(cx, pause.center());
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
    view.read_with(cx, |view, _| {
        assert!(!view.device_paused(crate::endpoint::LOCAL));
        assert!(view.device_paused(REMOTE_A));
        assert!(view.device_paused(REMOTE_B));
        assert_eq!(view.remote_devices_paused(), Some(true));
    });

    let pause = cx.debug_bounds("sidebar-pause-remote").unwrap();
    click_without_parking(cx, pause.center());
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
    view.read_with(cx, |view, _| {
        assert!(!view.device_paused(crate::endpoint::LOCAL));
        assert!(!view.device_paused(REMOTE_A));
        assert!(!view.device_paused(REMOTE_B));
        assert_eq!(view.remote_devices_paused(), Some(false));
    });
}

#[gpui::test]
fn partially_paused_remotes_pause_the_rest_first(cx: &mut gpui::TestAppContext) {
    let (view, cx) = pause_window(cx, &[(REMOTE_A, false), (REMOTE_B, true)]);
    view.read_with(cx, |view, _| {
        assert_eq!(view.remote_devices_paused(), Some(false));
        assert!(view.device_paused(REMOTE_A));
        assert!(!view.device_paused(REMOTE_B));
    });

    let pause = cx.debug_bounds("sidebar-pause-remote").unwrap();
    click_without_parking(cx, pause.center());
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
    view.read_with(cx, |view, _| {
        assert!(view.device_paused(REMOTE_A));
        assert!(view.device_paused(REMOTE_B));
        assert_eq!(view.remote_devices_paused(), Some(true));
    });

    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.command(crate::controls::Command::TogglePauseRemoteHosts, window, cx);
        });
    });
    view.read_with(cx, |view, _| {
        assert!(!view.device_paused(REMOTE_A));
        assert!(!view.device_paused(REMOTE_B));
        assert_eq!(view.remote_devices_paused(), Some(false));
    });
}
