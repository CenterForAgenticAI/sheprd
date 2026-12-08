use super::*;

/// The palette opens or makes a virtual machine only where one can run.
#[gpui::test]
fn virtual_machines_are_offered_on_macos_and_linux(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(fixture_window);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.open_palette(Filter::All, window, cx);
            let entries = &view.menu.palette.as_ref().unwrap().entries;
            for command in [Command::OpenMachine, Command::NewMachine] {
                let offered = entries.iter().any(
                    |entry| matches!(entry.action, Action::Native(listed) if listed == command),
                );
                assert_eq!(
                    offered,
                    cfg!(any(target_os = "macos", target_os = "linux")),
                    "{command:?}"
                );
            }
            view.dismiss_menu(window, cx);
        })
    });
}
