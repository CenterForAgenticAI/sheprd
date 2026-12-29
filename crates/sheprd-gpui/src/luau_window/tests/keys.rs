use super::super::{TERMINAL_CONTEXT, terminal_keys};
use moonframe::gpui_kit::{KeyBinding, KeyContext, Keymap, Keystroke, actions};

actions!(toolkit, [NextControl]);

/// What the toolkit's `Root` binds, as it does under every Moonframe window.
fn keymap() -> Keymap {
    let mut bindings = vec![
        KeyBinding::new("tab", NextControl, Some("Root")),
        KeyBinding::new("shift-tab", NextControl, Some("Root")),
        // Moonframe's New Window, off macOS.
        KeyBinding::new("ctrl-n", NextControl, Some("MoonframeApp")),
    ];
    bindings.extend(terminal_keys());
    Keymap::new(bindings)
}

/// How many bindings `key` matches with `contexts` focused.
fn bound(keymap: &Keymap, key: &'static str, contexts: &[&str]) -> usize {
    let input: Vec<Keystroke> = Keystroke::parse(key).into_iter().collect();
    assert_eq!(input.len(), 1, "{key}");
    let stack: Vec<KeyContext> = contexts
        .iter()
        .filter_map(|context| KeyContext::parse(context).ok())
        .collect();
    assert_eq!(stack.len(), contexts.len());
    let (bindings, pending) = keymap.bindings_for_input(&input, &stack);
    assert!(!pending);
    bindings.len()
}

#[test]
fn tab_and_ctrl_n_reach_the_terminal_rather_than_the_window() {
    let keymap = keymap();
    for key in ["tab", "shift-tab", "ctrl-n"] {
        let over = ["Root", "MoonframeApp", TERMINAL_CONTEXT];
        assert_eq!(bound(&keymap, key, &over), 0, "{key}");
    }
}

#[test]
fn tab_still_moves_focus_outside_sheprds_regions() {
    assert_eq!(bound(&keymap(), "tab", &["Root", "MoonframeApp"]), 1);
}

#[gpui::test]
#[allow(clippy::unwrap_used)]
fn a_saved_ctrl_n_command_wins_over_the_terminal_fallback(cx: &mut gpui::TestAppContext) {
    use crate::{Command, actions::RunCommand, app::InitialAppearance, keymap::Binding};

    cx.update(|cx| {
        let mut appearance = InitialAppearance::default();
        appearance.config.keybindings = crate::keymap::Keymap::with_overrides(
            &[("new_tab".into(), Binding::One("ctrl-n".into()))].into(),
            &Default::default(),
            &Default::default(),
        )
        .unwrap();
        cx.set_global(appearance);
        // Moonframe installs New Window, then host() adds its fallback
        // before Host::new installs Sheprd's configured commands.
        cx.bind_keys([KeyBinding::new("ctrl-n", NextControl, Some("MoonframeApp"))]);
        cx.bind_keys(terminal_keys());
        crate::bind_keys(cx);

        let stack = ["Root", "MoonframeApp", TERMINAL_CONTEXT]
            .map(|context| KeyContext::parse(context).unwrap());
        let input = [Keystroke::parse("ctrl-n").unwrap()];
        let (bindings, pending) = cx
            .key_bindings()
            .borrow()
            .bindings_for_input(&input, &stack);
        assert!(!pending);
        assert_eq!(bindings.len(), 1);
        assert!(bindings[0].action().partial_eq(&RunCommand {
            command: Command::Tab
        }));
    });
}
