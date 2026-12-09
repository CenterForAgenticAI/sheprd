//! The window's shortcuts and menu commands while a herdr-core pane holds the
//! keyboard (#1528).

use super::commands::{id, window_with_split};
use crate::{actions::RunCommand, controls::Command, sidebar::layout_tests::full_draw};
use gpui::TestAppContext;

/// A window command that sends Herdr 1 nothing used to end by focusing the
/// window's own handle, which nothing draws over a Herdr 2 tab: the keyboard
/// then sat on no drawn element and every shortcut and menu command read as
/// unavailable.
#[gpui::test]
fn window_commands_keep_a_focused_core_pane_and_stay_available(cx: &mut TestAppContext) {
    let (view, cx, tab) = window_with_split(cx, &["t1"]);
    cx.simulate_resize(gpui::size(gpui::px(900.), gpui::px(700.)));
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            // Past the handshake, so a command runs to its end.
            let selected = view.selected_endpoint;
            view.endpoints[selected].request_surface_for_test();
            view.show_core_pane(tab, &id("t1"), window, cx);
        });
        full_draw(window, cx).clear(cx);
    });
    let commands = [
        Command::ToggleSidebar,
        Command::ToggleSidebar,
        Command::ToggleStatusBar,
        Command::ToggleStatusBar,
    ];
    for command in commands {
        cx.update(|window, cx| {
            view.update(cx, |view, cx| view.command(command, window, cx));
            full_draw(window, cx).clear(cx);
            assert!(
                view.read(cx).core_terminals.focused(window, cx),
                "{command:?} took the keyboard from the Herdr 2 pane"
            );
            for available in [Command::ToggleSidebar, Command::Tab] {
                assert!(
                    window.is_action_available(&RunCommand { command: available }, cx),
                    "{available:?} unavailable after {command:?}"
                );
            }
        });
    }
}
