use super::commands::window_with_split;
use crate::{
    NavigationTarget,
    browser::{Location, Store},
    core_terminals::{keyboard_free, panes::Panes},
    menu::{Page, WorkspaceAction},
};
use gpui::{Point, TestAppContext};
use sheprd_backend::TerminalId;
use std::path::Path;

#[gpui::test]
fn a_waiting_pane_takes_the_keyboard_only_while_nothing_newer_holds_it(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let window = cx.focus_handle();
        let picker = cx.focus_handle();
        assert!(keyboard_free(None, &window));
        assert!(keyboard_free(Some(&window), &window));
        assert!(!keyboard_free(Some(&picker), &window));
    });
}

/// Right-clicking or double-clicking a kept workspace navigates to it (which
/// arms `reveal_kept_workspace`) and opens the menu or rename dialog in the
/// same gesture. The next poll's reveal must not pull focus back to the
/// workspace's terminal or chat, leaving the rename dialog unfocused and
/// unselected.
#[gpui::test]
fn revealing_a_kept_workspace_keeps_rename_dialog_focused_and_selected(cx: &mut TestAppContext) {
    let (view, cx, old_tab) = window_with_split(cx, &["t1"]);
    cx.simulate_resize(gpui::size(gpui::px(900.), gpui::px(700.)));
    let (workspace, pane_focus) = cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let id = TerminalId::new("t1").unwrap();
            let workspace = view
                .open_kept_workspace(
                    Some("lucky-forest"),
                    Path::new("/src/lucky-forest"),
                    Location::core_terminal(Panes::single(id.clone()), false),
                    window,
                    cx,
                )
                .unwrap();
            let scope = crate::browser::scope(&view.endpoints[0]);
            let tab = cx
                .global::<Store>()
                .in_workspace(&scope, &workspace)
                .next()
                .unwrap()
                .id;
            let pane = view
                .core_terminals
                .views
                .remove(&(old_tab, id.clone()))
                .unwrap();
            let pane_focus = pane.read(cx).focus_handle().clone();
            view.core_terminals.views.insert((tab, id.clone()), pane);
            view.show_core_pane(tab, &id, window, cx);
            view.refresh_core_session(cx);
            (workspace, pane_focus)
        })
    });

    // Double-click path: navigate (sets `reveal = true`) and open Rename dialog.
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            assert!(view.navigate_endpoint(
                crate::endpoint::LOCAL,
                NavigationTarget::Workspace(&workspace),
                cx,
            ));
            view.open_workspace_dialog_for(
                &workspace,
                WorkspaceAction::Rename,
                Point::default(),
                window,
                cx,
            );
            view.reveal_kept_workspace(window, cx);
            assert_eq!(view.menu.page, Some(Page::Dialog(WorkspaceAction::Rename)));
            assert!(
                view.menu.focus.is_focused(window),
                "rename dialog must keep keyboard focus after reveal_kept_workspace"
            );
            assert!(!pane_focus.is_focused(window));
            let input = view.menu.input.as_ref().expect("rename input");
            assert_eq!(input.text, "lucky-forest");
            assert_eq!(input.selection, 0..input.text.len());

            // Right-click popover -> reveal -> Rename tile path.
            view.dismiss_menu(window, cx);
            assert!(view.navigate_endpoint(
                crate::endpoint::LOCAL,
                NavigationTarget::Workspace(&workspace),
                cx,
            ));
            view.open_workspace_menu(&workspace, Point::default(), window, cx);
            view.reveal_kept_workspace(window, cx);
            assert!(
                view.menu.focus.is_focused(window),
                "workspace menu must keep keyboard focus after reveal_kept_workspace"
            );
        });
        window.draw(cx).clear(cx);
    });
    let rename = cx
        .debug_bounds("workspace-menu-Rename")
        .expect("Rename tile in workspace popover")
        .center();
    cx.simulate_click(rename, gpui::Modifiers::default());
    cx.update(|window, cx| {
        let view = view.read(cx);
        assert_eq!(view.menu.page, Some(Page::Dialog(WorkspaceAction::Rename)));
        assert!(view.menu.focus.is_focused(window));
        assert!(!pane_focus.is_focused(window));
        let input = view.menu.input.as_ref().expect("rename input");
        assert_eq!(input.text, "lucky-forest");
        assert_eq!(input.selection, 0..input.text.len());
    });
}
