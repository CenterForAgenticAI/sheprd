#![allow(clippy::expect_used)]

use super::super::{SheprdRegion, keep_terminal_focus};
use crate::{
    embed::{Host, Region},
    menu::{Page, WorkspaceAction},
    sidebar::layout_tests::fixture_window,
};
use gpui::{
    AnyView, AppContext as _, Context, Entity, FocusHandle, InteractiveElement as _, IntoElement,
    ParentElement as _, Point, Render, Styled as _, TestAppContext, Window, div, px, size,
};

/// A Moonframe-like outer window that tracks its own host focus around
/// `SheprdRegion` (which installs `keep_terminal_focus` and draws `Overlay`).
struct HostWindow {
    focus: FocusHandle,
    worktrees: AnyView,
    region: Entity<SheprdRegion>,
}

impl Render for HostWindow {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("moonframe-host-window")
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .child(div().w(px(280.)).h_full().child(self.worktrees.clone()))
            .child(div().flex_1().h_full().child(self.region.clone()))
    }
}

/// With `keep_terminal_focus` installed on `SheprdRegion`, moving focus to the
/// enclosing Moonframe host or clearing focus while Rename is open runs
/// `reclaim_focus` and returns keyboard focus to the Rename dialog so typing
/// still replaces the preselected title. Once the dialog closes, idle host
/// focus returns to the terminal instead.
#[gpui::test]
fn host_focus_reclaim_keeps_rename_dialog_focused_and_selected(cx: &mut TestAppContext) {
    let mut main = None;
    let mut host_focus = None;
    let (_, cx) = cx.add_window_view(|window, cx| {
        crate::bind_keys(cx);
        let view = cx.new(|cx| {
            let mut view = fixture_window(window, cx);
            view.hosted = true;
            view.live.status = crate::state::ConnectionStatus::Connected;
            view
        });
        main = Some(view.clone());
        let host = Host::from_window(view);
        let worktrees = host.region(Region::Worktrees, cx);
        let region = cx.new(|cx| SheprdRegion {
            overlay: Some(host.region(Region::Overlay, cx)),
            _focus: keep_terminal_focus(host.clone(), window, cx),
            _sizes: None,
            view: Some(host.main()),
        });
        let focus = cx.focus_handle();
        host_focus = Some(focus.clone());
        HostWindow {
            focus,
            worktrees,
            region,
        }
    });
    let main = main.expect("window view built");
    let host_focus = host_focus.expect("host focus handle built");

    cx.simulate_resize(size(px(900.), px(700.)));
    cx.update(|window, cx| {
        window.activate_window();
        window.draw(cx).clear(cx);
    });
    cx.run_until_parked();

    // Open Rename dialog and draw so `menu-overlay` enters the focus tree under
    // the enclosing `HostWindow`.
    let label = cx.update(|window, cx| {
        let label = main.update(cx, |view, cx| {
            view.open_workspace_dialog_for(
                "w3",
                WorkspaceAction::Rename,
                Point::default(),
                window,
                cx,
            );
            view.live.snapshot.as_ref().expect("snapshot").workspaces[3]
                .label
                .clone()
        });
        window.draw(cx).clear(cx);
        label
    });
    cx.run_until_parked();

    // Moving focus to the enclosing Moonframe host triggers `on_focus_out` ->
    // deferred `reclaim_focus`, which must restore `menu.focus`, not `focus`.
    cx.update(|window, cx| {
        window.focus(&host_focus, cx);
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        let view = main.read(cx);
        assert_eq!(view.menu.page, Some(Page::Dialog(WorkspaceAction::Rename)));
        assert!(
            view.menu.focus.is_focused(window),
            "reclaim_focus should return host focus to the open Rename dialog"
        );
        assert!(!view.focus.is_focused(window));
        let input = view.menu.input.as_ref().expect("rename input");
        assert_eq!(input.text, label);
        assert_eq!(input.selection, 0..label.len());
    });

    // Clearing focus triggers `on_focus_lost` -> deferred `reclaim_focus`,
    // which must likewise restore `menu.focus`.
    cx.update(|window, cx| {
        window.blur(cx);
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        let view = main.read(cx);
        assert!(
            view.menu.focus.is_focused(window),
            "reclaim_focus should restore focus to the open Rename dialog after blur"
        );
    });

    // Typing replaces the preselected title directly.
    cx.simulate_keystrokes("renamed");
    cx.update(|window, cx| {
        let view = main.read(cx);
        assert!(view.menu.focus.is_focused(window));
        assert_eq!(
            view.menu.input.as_ref().map(|input| input.text.as_str()),
            Some("renamed")
        );
    });

    // After closing the dialog, idle host focus returns to the terminal.
    cx.update(|window, cx| {
        main.update(cx, |view, cx| view.dismiss_menu(window, cx));
        window.draw(cx).clear(cx);
        window.focus(&host_focus, cx);
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        let view = main.read(cx);
        assert!(view.menu.page.is_none());
        assert!(
            view.focus.is_focused(window),
            "reclaim_focus should return host focus to the terminal once the dialog closes"
        );
    });
}
