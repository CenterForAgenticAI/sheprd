use super::*;
use core::prelude::v1::test;

/// Sheprd as seen from outside a Herdr pane. Tests never reach the real
/// control socket, which would type into the developer's own agent.
fn unreachable(_: String) -> crate::Result<crate::control::NotesTo> {
    Err(crate::Error::MissingStateRoot)
}

fn open(
    feedback: Option<PathBuf>,
    cx: &mut TestAppContext,
) -> (Entity<MockupWindow>, &mut VisualTestContext) {
    open_sending(feedback, unreachable, cx)
}

fn open_sending(
    feedback: Option<PathBuf>,
    send_notes: feedback::SendNotes,
    cx: &mut TestAppContext,
) -> (Entity<MockupWindow>, &mut VisualTestContext) {
    cx.update(|cx| cx.bind_keys(key_bindings()));
    let (view, cx) = cx.add_window_view(|window, cx| {
        MockupWindow::new(
            super::super::demo::mockup(),
            Setup {
                config: Config::default(),
                themes: super::super::themes(&Config::default(), None),
                theme: 0,
                feedback,
                send_notes,
            },
            window,
            cx,
        )
    });
    cx.simulate_resize(size(px(1400.), px(900.)));
    draw(cx);
    (view, cx)
}

// Selectors are `&'static`; a test leaks the few it formats.
fn bounds(cx: &mut VisualTestContext, selector: String) -> Option<Bounds<Pixels>> {
    cx.debug_bounds(selector.leak())
}

fn draw(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
}

#[test]
fn letters_and_widths() {
    assert_eq!((letter(0), letter(2), letter(25)), ('A', 'C', 'Z'));
    assert_eq!(letter(26), '?');
    assert_eq!(Width::Narrow.of(px(300.)), px(198.));
    assert_eq!(Width::Design.of(px(300.)), px(300.));
    assert_eq!(Width::Wide.of(px(300.)), px(450.));
}

#[gpui::test]
fn every_variant_is_framed_at_its_design_width(cx: &mut TestAppContext) {
    let (view, cx) = open(None, cx);
    let (count, frame) = view.read_with(cx, |view, _| (view.cards.len(), view.mockup.frame));
    assert!(count >= 3);
    let grid = cx.debug_bounds("mockup-grid").unwrap();
    for index in 0..count {
        let key = letter(index);
        let card = bounds(cx, format!("variant-{key}")).unwrap();
        let inner = bounds(cx, format!("frame-{key}")).unwrap();
        assert_eq!(inner.size.width, frame.width, "{key}");
        assert!(inner.size.height >= frame.height, "{key}");
        assert!(card.contains(&inner.origin), "{key}");
        assert!(
            card.left() >= grid.left() && card.top() >= grid.top(),
            "{key}"
        );
    }
    // Wider frames follow the width setting.
    view.update(cx, |view, cx| {
        view.width = Width::Wide;
        cx.notify();
    });
    draw(cx);
    assert_eq!(
        cx.debug_bounds("frame-A").unwrap().size.width,
        Width::Wide.of(frame.width)
    );
}

#[gpui::test]
fn number_keys_show_one_variant_and_zero_shows_all(cx: &mut TestAppContext) {
    let (view, cx) = open(None, cx);
    cx.simulate_keystrokes("2");
    draw(cx);
    view.read_with(cx, |view, _| assert_eq!(view.solo, Some(1)));
    assert!(cx.debug_bounds("variant-A").is_none());
    assert!(cx.debug_bounds("variant-B").is_some());
    // Past the last variant, or 0, is every variant again.
    cx.simulate_keystrokes("9");
    view.read_with(cx, |view, _| assert_eq!(view.solo, None));
    cx.simulate_keystrokes("3 0");
    draw(cx);
    view.read_with(cx, |view, _| assert_eq!(view.solo, None));
    assert!(cx.debug_bounds("variant-A").is_some());
    // While a note has focus, digits are text for it.
    view.update_in(cx, |view, window, cx| {
        let focus = view.cards[0].note.read(cx).focus.clone();
        window.focus(&focus, cx);
    });
    cx.simulate_input("2");
    cx.simulate_keystrokes("2");
    view.read_with(cx, |view, cx| {
        assert_eq!(view.solo, None);
        assert_eq!(view.cards[0].note.read(cx).text(), "22");
    });
    // Escape hands the keys back to the window.
    cx.simulate_keystrokes("escape 1");
    view.read_with(cx, |view, _| assert_eq!(view.solo, Some(0)));
}

#[gpui::test]
fn escape_preserves_composing_notes_and_leaves_committed_notes(cx: &mut TestAppContext) {
    let (view, cx) = open(None, cx);
    let notes = view.read_with(cx, |view, _| {
        [view.cards[0].note.clone(), view.overall.clone()]
    });
    for note in notes {
        note.update_in(cx, |note, window, cx| {
            window.focus(&note.focus, cx);
            note.replace_and_mark_text_in_range(None, "に", Some(1..1), window, cx);
            assert!(note.is_composing());
        });
        cx.simulate_keystrokes("escape");
        cx.update(|window, cx| {
            assert!(note.read(cx).focus.is_focused(window));
        });
        note.update_in(cx, |note, window, cx| {
            note.replace_text_in_range(None, "日本", window, cx);
            assert!(!note.is_composing());
        });
        cx.simulate_keystrokes("escape");
        cx.update(|window, cx| {
            assert!(view.read(cx).focus.is_focused(window));
            assert_eq!(note.read(cx).text(), "日本");
        });
    }
}

#[gpui::test]
fn theme_changes_reach_variants_and_notes(cx: &mut TestAppContext) {
    let (view, cx) = open(None, cx);
    let nord = Theme::builtin("Nord").unwrap();
    let index = view.read_with(cx, |view, _| {
        view.themes
            .iter()
            .position(|(name, _)| name == "Nord")
            .unwrap()
    });
    let button = bounds(cx, format!("mockup-theme-{index}")).unwrap();
    cx.simulate_click(button.center(), Modifiers::default());
    draw(cx);
    cx.update(|_, cx| {
        assert_eq!(cx.global::<Look>().theme, nord);
        assert_eq!(view.read(cx).look.theme, nord);
    });
}

static SENT: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

fn to_agent(text: String) -> crate::Result<crate::control::NotesTo> {
    SENT.lock().unwrap().push(text);
    Ok(crate::control::NotesTo::Agent)
}

#[gpui::test]
fn picks_and_notes_go_to_the_agent_and_not_the_file(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("feedback.md");
    let (view, cx) = open_sending(Some(path.clone()), to_agent, cx);
    let pick = cx.debug_bounds("mockup-pick-C").unwrap();
    cx.simulate_click(pick.center(), Modifiers::default());
    let send = cx.debug_bounds("mockup-send").unwrap();
    cx.simulate_click(send.center(), Modifiers::default());
    cx.run_until_parked();
    let sent = SENT.lock().unwrap().clone();
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert!(sent[0].contains("Picked: C\n"), "{}", sent[0]);
    assert!(!path.exists());
    view.read_with(cx, |view, _| {
        assert!(!view.sending);
        assert_eq!(view.status.as_ref(), "Sent to the agent");
    });
}

#[gpui::test]
fn picks_and_notes_are_sent_to_the_feedback_file(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("feedback.md");
    let (view, cx) = open(Some(path.clone()), cx);
    let pick = cx.debug_bounds("mockup-pick-B").unwrap();
    cx.simulate_click(pick.center(), Modifiers::default());
    view.update_in(cx, |view, window, cx| {
        assert!(view.cards[1].picked);
        let focus = view.cards[1].note.read(cx).focus.clone();
        window.focus(&focus, cx);
    });
    cx.simulate_input("tighter spacing");
    cx.simulate_keystrokes("cmd-enter");
    cx.run_until_parked();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("Picked: B\n"), "{text}");
    assert!(text.contains("[picked]: tighter spacing\n"), "{text}");
    assert!(text.contains("- A ("), "{text}");
    view.read_with(cx, |view, _| {
        assert!(!view.sending);
        assert!(view.status.starts_with("Saved to "), "{}", view.status);
    });
    // Sending again replaces the file with the current state.
    let send = cx.debug_bounds("mockup-send").unwrap();
    cx.simulate_click(pick.center(), Modifiers::default());
    cx.simulate_click(send.center(), Modifiers::default());
    cx.run_until_parked();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("Picked: none\n"), "{text}");
}

#[gpui::test]
fn view_variants_keep_their_state_across_theme_changes(cx: &mut TestAppContext) {
    let (view, cx) = open(None, cx);
    let views = view.read_with(cx, |view, _| {
        view.cards
            .iter()
            .filter_map(|card| card.view.as_ref().map(AnyView::entity_id))
            .collect::<Vec<_>>()
    });
    assert!(!views.is_empty(), "the demo shows a stateful variant");
    view.update(cx, |view, cx| view.set_theme(1, cx));
    draw(cx);
    view.read_with(cx, |view, _| {
        let after: Vec<_> = view
            .cards
            .iter()
            .filter_map(|card| card.view.as_ref().map(AnyView::entity_id))
            .collect();
        assert_eq!(after, views);
    });
}

static CLICKED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

fn to_agent_by_click(text: String) -> crate::Result<crate::control::NotesTo> {
    CLICKED.lock().unwrap().push(text);
    Ok(crate::control::NotesTo::Agent)
}

/// A press then release on `at`, as macOS sends the click that also
/// activates an inactive window when `first_mouse` is set.
fn click(cx: &mut VisualTestContext, at: Point<Pixels>, first_mouse: bool) {
    cx.simulate_event(MouseDownEvent {
        position: at,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
        click_count: 1,
        first_mouse,
    });
    cx.simulate_event(MouseUpEvent {
        position: at,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
        click_count: 1,
    });
}

/// One click sends, whether it also activates the window or ends typing in
/// a note; the button says so while it runs, takes no second click
/// meanwhile, and offers to send again after, with the outcome in color.
#[gpui::test]
fn one_click_sends_and_the_button_shows_each_state(cx: &mut TestAppContext) {
    let (view, cx) = open_sending(None, to_agent_by_click, cx);
    view.read_with(cx, |view, _| {
        assert_eq!(send_label(view.sending, view.outcome), "Send to agent");
    });
    let send = cx.debug_bounds("mockup-send").unwrap().center();
    // While a send runs, the button says so and a click is not a second send.
    view.update(cx, |view, cx| view.send(cx));
    view.read_with(cx, |view, _| {
        assert!(view.sending);
        assert_eq!(send_label(view.sending, view.outcome), "Sending...");
    });
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
    assert_eq!(cx.debug_bounds("mockup-send").unwrap().center(), send);
    // A whole click while it runs: press and release before it finishes.
    cx.update(|window, cx| {
        for event in [
            PlatformInput::MouseDown(MouseDownEvent {
                position: send,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
                first_mouse: false,
            }),
            PlatformInput::MouseUp(MouseUpEvent {
                position: send,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }),
        ] {
            window.dispatch_event(event, cx);
        }
    });
    cx.run_until_parked();
    assert_eq!(CLICKED.lock().unwrap().len(), 1);
    view.read_with(cx, |view, _| {
        assert!(!view.sending);
        assert_eq!(view.outcome, Some(Outcome::Sent));
        assert_eq!(send_label(view.sending, view.outcome), "Send again");
        assert_eq!(view.status.as_ref(), "Sent to the agent");
    });
    // The button has not moved, so the click that also activates the window
    // lands on it again, and sends.
    draw(cx);
    assert_eq!(cx.debug_bounds("mockup-send").unwrap().center(), send);
    click(cx, send, true);
    assert_eq!(CLICKED.lock().unwrap().len(), 2);
    // With a note being typed, the first click still sends.
    view.update_in(cx, |view, window, cx| {
        let focus = view.overall.read(cx).focus.clone();
        window.focus(&focus, cx);
    });
    cx.simulate_input("ship B");
    draw(cx);
    click(cx, send, false);
    cx.run_until_parked();
    let sent = CLICKED.lock().unwrap().clone();
    assert_eq!(sent.len(), 3, "{sent:?}");
    assert!(sent[2].contains("Overall: ship B"), "{}", sent[2]);
}

#[test]
fn outcomes_read_as_sent_held_or_failed() {
    use feedback::Sent;
    assert_eq!(Outcome::of(&Ok(Sent::Agent)), Outcome::Sent);
    assert_eq!(Outcome::of(&Ok(Sent::Kept)), Outcome::Held);
    let unreached = || crate::Error::MissingStateRoot;
    for held in [
        Sent::Unconfirmed {
            source: unreached(),
        },
        Sent::File {
            path: "feedback.md".into(),
            unreached: unreached(),
        },
        Sent::Printed {
            unreached: unreached(),
        },
    ] {
        assert_eq!(Outcome::of(&Ok(held)), Outcome::Held);
    }
    assert_eq!(Outcome::of(&Err(unreached())), Outcome::Failed);
    let theme = Theme::default();
    let colors = [Outcome::Sent, Outcome::Held, Outcome::Failed].map(|o| o.color(&theme));
    assert!(colors[0] != colors[1] && colors[1] != colors[2] && colors[0] != colors[2]);
}
