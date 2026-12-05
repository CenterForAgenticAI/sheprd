//! The status bar at the window's foot: Toggle Status Bar hides and restores
//! it for the session, and `[status_bar] show` in the config chooses where it starts.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::SheprdWindow;
use crate::{
    controls::Command,
    sidebar::layout_tests::{fixture_window, full_draw},
};
use gpui::{Bounds, Pixels, TestAppContext, px, size};

fn run(view: &gpui::Entity<SheprdWindow>, command: Command, cx: &mut gpui::VisualTestContext) {
    cx.update(|window, cx| view.update(cx, |view, cx| view.command(command, window, cx)));
}

/// The status bar's bounds after a full draw, if it was drawn.
fn status_bar(cx: &mut gpui::VisualTestContext) -> Option<Bounds<Pixels>> {
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
    cx.debug_bounds("connection-status")
}

fn terminal(cx: &mut gpui::VisualTestContext) -> Bounds<Pixels> {
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
    cx.debug_bounds("terminal").unwrap()
}

#[gpui::test]
fn toggle_hides_and_restores_the_status_bar(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(fixture_window);
    assert!(status_bar(cx).is_some());

    run(&view, Command::ToggleStatusBar, cx);
    assert!(!view.read_with(cx, |view, _| view.status_bar_visible));
    assert!(status_bar(cx).is_none());

    run(&view, Command::ToggleStatusBar, cx);
    assert!(view.read_with(cx, |view, _| view.status_bar_visible));
    assert!(status_bar(cx).is_some());
}

/// Hiding the bar hands its rows to the terminal, which then reaches the
/// window's foot, and showing it takes them back.
#[gpui::test]
fn the_terminal_takes_the_rows_the_bar_gives_up(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(fixture_window);
    cx.simulate_resize(size(px(1000.), px(600.)));
    let shown = terminal(cx);
    let bar = status_bar(cx).unwrap();
    assert_eq!(shown.bottom(), bar.top());

    run(&view, Command::ToggleStatusBar, cx);
    let hidden = terminal(cx);
    assert_eq!(hidden.origin, shown.origin);
    assert_eq!(hidden.size.width, shown.size.width);
    assert_eq!(hidden.size.height, shown.size.height + bar.size.height);
    assert_eq!(hidden.bottom(), bar.bottom());

    run(&view, Command::ToggleStatusBar, cx);
    assert_eq!(terminal(cx), shown);
}

/// The real constructor reads `[status_bar] show` from the loaded config, and the
/// toggle still brings the bar back in a window that started without it.
#[cfg(feature = "integration-test")]
#[gpui::test]
fn a_new_window_starts_with_the_configured_status_bar(cx: &mut TestAppContext) {
    for configured in [true, false] {
        cx.update(|cx| {
            let mut appearance = crate::app::InitialAppearance::default();
            appearance.config.status_bar.show = configured;
            cx.set_global(appearance);
        });
        let (view, cx) = cx.add_window_view(|window, cx| {
            SheprdWindow::new(
                sheprd_client::ConnectTarget::Socket("/unused-status-bar-test.sock".into()),
                window,
                cx,
                true,
            )
        });
        assert_eq!(
            view.read_with(cx, |view, _| view.status_bar_visible),
            configured
        );
        assert_eq!(status_bar(cx).is_some(), configured);
        run(&view, Command::ToggleStatusBar, cx);
        assert_eq!(status_bar(cx).is_some(), !configured);
    }
}

/// The refused host's address is the item's only purpose, so a click has to
/// reach the opener. Nothing rendered this item in a test before, which is how
/// it could show an address no click could reach.
#[gpui::test]
fn the_tailscale_item_opens_the_address_it_shows(cx: &mut TestAppContext) {
    use sheprd_client::{SshFailure, TailscaleCheck};

    let (view, cx) = cx.add_window_view(fixture_window);
    let address = "https://login.tailscale.com/a/clicks";
    view.update(cx, |view, _| {
        view.endpoints[0].live.ssh_failure = Some(SshFailure::Tailscale(
            TailscaleCheck::from_address(address).unwrap(),
        ));
    });

    cx.update(|window, cx| full_draw(window, cx).clear(cx));
    let item = cx
        .debug_bounds("status-tailscale")
        .expect("the item is drawn");

    cx.simulate_click(item.center(), gpui::Modifiers::default());
    assert_eq!(cx.opened_url().as_deref(), Some(address));
}

/// The transport reports `PermissionDenied`, so a check usually reaches the
/// window as a sentence and not as a typed failure. The item reads the endpoint's
/// answer, which is the prompt's answer too: a gate on the failure alone showed
/// nothing for the one case this item exists for.
#[gpui::test]
fn the_tailscale_item_shows_the_address_a_sentence_names(cx: &mut TestAppContext) {
    use sheprd_client::TailscaleCheck;

    let (view, cx) = cx.add_window_view(fixture_window);
    let address = "https://login.tailscale.com/a/textpath";
    view.update(cx, |view, _| {
        view.endpoints[0].live.error = Some(format!(
            "Tailscale SSH wants you to verify your identity: open {address} to authenticate, then try again"
        ));
        view.endpoints[0].observe_tailscale();
    });

    cx.update(|window, cx| full_draw(window, cx).clear(cx));
    assert!(
        cx.debug_bounds("status-tailscale").is_some(),
        "a check the transport reported as text is still a check"
    );
    assert_eq!(
        view.read_with(cx, |view, _| view.endpoints[0]
            .tailscale_check()
            .and_then(TailscaleCheck::url)
            .map(str::to_owned)),
        Some(address.to_owned())
    );
}

/// No check, no item: the bar must not offer to open an address nobody asked
/// for.
#[gpui::test]
fn the_tailscale_item_is_absent_when_nothing_waits(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(fixture_window);
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
    assert!(cx.debug_bounds("status-tailscale").is_none());
    assert!(view.read_with(cx, |view, _| view.endpoints[0].tailscale_check().is_none()));
}

/// Multi-line SSH or host-script stderr in `local_error` must stay on a single
/// row inside the status bar rather than wrapping onto two clipped lines.
#[gpui::test]
fn multiline_connection_errors_fit_inside_the_status_bar_height(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = fixture_window(window, cx);
        view.live.status = crate::state::ConnectionStatus::Connected;
        view.local_error = Some(
            "Could not start Pi in the new worktree: host script failed (exit status: 255):\n\
             relay-connect: the relay answered Limited\n\
             Connection closed by UNKNOWN port 65535"
                .into(),
        );
        view
    });
    cx.simulate_resize(size(px(720.), px(600.)));
    let bar = status_bar(cx).expect("status bar drawn");
    let message = cx
        .debug_bounds("connection-message")
        .expect("connection message drawn");
    assert!(
        message.top() >= bar.top() && message.bottom() <= bar.bottom(),
        "connection message {message:?} must stay vertically inside status bar {bar:?}"
    );
    assert!(
        message.right() <= bar.right(),
        "connection message {message:?} must stay horizontally inside status bar {bar:?}"
    );
    assert!(
        !view
            .read_with(cx, |view, _| view.connection_message().unwrap_or_default())
            .contains('\n'),
        "connection message must not contain line breaks"
    );
}

/// Draws, lets the bar's measurement ask for its next frame, and draws again,
/// as a real window does when the bar's room changes.
fn settle(cx: &mut gpui::VisualTestContext) {
    for _ in 0..3 {
        cx.update(|window, cx| {
            full_draw(window, cx).clear(cx);
            window.simulate_next_frame(cx);
        });
    }
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
}

/// A bar too narrow for its buttons moves the least important, Report issue
/// first, behind a "+N" button whose shelf draws them; a wide one keeps all.
#[gpui::test]
fn a_full_bar_moves_its_least_important_items_to_the_shelf(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(fixture_window);
    cx.simulate_resize(size(px(1400.), px(600.)));
    settle(cx);
    assert!(cx.debug_bounds("report-issue").is_some());
    assert!(cx.debug_bounds("status-overflow").is_none());

    cx.simulate_resize(size(px(560.), px(600.)));
    settle(cx);
    let bar = status_bar(cx).expect("status bar drawn");
    let chip = cx
        .debug_bounds("status-overflow")
        .expect("the +N button is drawn");
    assert!(chip.right() <= bar.right());
    assert!(
        cx.debug_bounds("report-issue").is_none(),
        "Report issue leaves first"
    );
    let version = cx.debug_bounds("status-version").expect("version stays");
    assert!(version.right() <= bar.right());

    cx.simulate_click(chip.center(), gpui::Modifiers::default());
    settle(cx);
    assert!(view.read_with(cx, |view, _| view.status_overflow.is_open()));
    let shelf = cx.debug_bounds("status-shelf").expect("the shelf opens");
    assert!(shelf.bottom() <= bar.top(), "the shelf rises above the bar");
    let issue = cx
        .debug_bounds("report-issue")
        .expect("the shelf draws what left the bar");
    assert!(shelf.contains(&issue.center()));

    cx.simulate_resize(size(px(1400.), px(600.)));
    settle(cx);
    assert!(cx.debug_bounds("status-overflow").is_none());
    assert!(cx.debug_bounds("status-shelf").is_none());
    assert!(!view.read_with(cx, |view, _| view.status_overflow.is_open()));
}

/// `overflow = "shrink"` keeps every item in the bar, as before the shelf.
#[gpui::test]
fn a_shrinking_bar_keeps_every_item(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(fixture_window);
    view.update(cx, |view, _| {
        view.config.status_bar.overflow = crate::config::status_bar::Overflow::Shrink;
    });
    cx.simulate_resize(size(px(560.), px(600.)));
    settle(cx);
    assert!(cx.debug_bounds("status-overflow").is_none());
    assert!(cx.debug_bounds("report-issue").is_some());
}
