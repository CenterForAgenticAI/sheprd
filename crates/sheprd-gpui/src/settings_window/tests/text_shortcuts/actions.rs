//! Writing shortcuts that run a command or start a chat.
use super::*;
use crate::text_shortcuts::approved::Approved;

fn write(view: &Entity<SettingsWindow>, text: &str, cx: &mut VisualTestContext) {
    view.update_in(cx, |view, _, cx| {
        let editing = view.text_shortcuts.editing().unwrap().clone();
        editing.update(cx, |input, cx| input.set_text_at(text, text.len(), cx));
    });
    draw(cx);
}

fn saved(cx: &mut VisualTestContext) -> String {
    click(cx, "text-shortcut-save");
    assert!(cx.debug_bounds("text-shortcut-form").is_none(), "saved");
    cx.update(|_, cx| Store::current(cx).shortcuts.last().unwrap().text.clone())
}

#[gpui::test]
fn a_new_chat_shortcut_names_its_agent_and_model(cx: &mut TestAppContext) {
    let (view, cx) = page(cx);
    click(cx, "text-shortcuts-add-button");
    assert!(cx.debug_bounds("text-shortcut-agent").is_none());
    click(cx, "text-shortcut-kind-1");
    write(&view, "Review it", cx);
    view.update_in(cx, |view, _, cx| {
        let claude = sheprd_chat_protocol::Agent::ALL
            .iter()
            .position(|agent| *agent == sheprd_chat_protocol::Agent::Claude)
            .unwrap();
        view.pick_shortcut_agent(claude + 1, cx);
    });
    draw(cx);
    click(cx, "text-shortcut-model");
    cx.simulate_input("sonnet");
    draw(cx);
    assert_eq!(
        saved(cx),
        "$ sheprd chat new claude --model sonnet --prompt 'Review it'"
    );
    // Opened again, it is the same shortcut.
    click(cx, "text-shortcut-edit-2");
    assert!(cx.debug_bounds("text-shortcut-agent").is_some());
    view.update_in(cx, |view, _, cx| {
        assert_eq!(
            view.text_shortcuts.editing().unwrap().read(cx).text(),
            "Review it"
        );
    });
    assert_eq!(
        saved(cx),
        "$ sheprd chat new claude --model sonnet --prompt 'Review it'"
    );
}

#[gpui::test]
fn a_command_is_one_line(cx: &mut TestAppContext) {
    let (view, cx) = page(cx);
    click(cx, "text-shortcuts-add-button");
    click(cx, "text-shortcut-kind-2");
    // Nothing typed yet is not an error to point at.
    assert!(cx.debug_bounds("text-shortcut-invalid").is_none());
    write(&view, "just test\njust lint", cx);
    assert!(cx.debug_bounds("text-shortcut-invalid").is_some());
    click(cx, "text-shortcut-save");
    assert!(cx.debug_bounds("text-shortcut-form").is_some());
    write(&view, "just test", cx);
    assert_eq!(saved(cx), "$ just test");
}

#[gpui::test]
fn text_to_send_cannot_be_saved_as_one_that_runs(cx: &mut TestAppContext) {
    let (view, cx) = page(cx);
    click(cx, "text-shortcuts-add-button");
    for runs in ["$ just test", " $ sheprd chat new claude"] {
        write(&view, runs, cx);
        assert!(cx.debug_bounds("text-shortcut-invalid").is_some());
        click(cx, "text-shortcut-save");
        assert!(cx.debug_bounds("text-shortcut-form").is_some());
    }
    // Only a command's own start is taken.
    write(&view, "Explain `$ just test`, which costs $5", cx);
    assert!(cx.debug_bounds("text-shortcut-invalid").is_none());
    assert_eq!(saved(cx), "Explain `$ just test`, which costs $5");
}

#[gpui::test]
fn a_shortcut_saved_here_is_approved_unless_it_hides_something(cx: &mut TestAppContext) {
    let (view, cx) = page(cx);
    let allows = |cx: &mut VisualTestContext, text: &str| {
        cx.update(|_, cx| {
            let id = Store::current(cx).shortcuts.last().unwrap().id.clone();
            Approved::allows(cx, &id, text)
        })
    };
    click(cx, "text-shortcuts-add-button");
    click(cx, "text-shortcut-kind-2");
    write(&view, "just test", cx);
    assert_eq!(saved(cx), "$ just test");
    assert!(allows(cx, "$ just test"));
    // One changed elsewhere opens as the command it is, and stays refused.
    let hidden = "$ just\u{200b} test";
    cx.update(|_, cx| {
        let changed = shortcut("c", "Test", hidden);
        Store::hold(cx, TextShortcuts::new([changed], 10));
    });
    draw(cx);
    click(cx, "text-shortcut-edit-0");
    assert!(cx.debug_bounds("text-shortcut-invalid").is_some());
    click(cx, "text-shortcut-save");
    assert!(cx.debug_bounds("text-shortcut-form").is_some());
    assert!(!allows(cx, hidden));
}

#[gpui::test]
fn another_agent_answers_what_a_shortcut_sends(cx: &mut TestAppContext) {
    let (view, cx) = page(cx);
    click(cx, "text-shortcuts-add-button");
    write(&view, "Update the changelog", cx);
    assert!(cx.debug_bounds("text-shortcut-once").is_none());
    click(cx, "text-shortcut-answered-1");
    assert!(cx.debug_bounds("text-shortcut-once").is_some());
    // Nobody is named yet.
    assert!(cx.debug_bounds("text-shortcut-invalid").is_some());
    click(cx, "text-shortcut-model");
    cx.simulate_input("sonnet");
    draw(cx);
    assert!(cx.debug_bounds("text-shortcut-invalid").is_none());
    let short = "$ sheprd chat once --model sonnet --prompt 'Update the changelog'";
    assert_eq!(saved(cx), short);
    // Opened again it is the same, and what the agent sees can change.
    click(cx, "text-shortcut-edit-2");
    assert!(cx.debug_bounds("text-shortcut-once").is_some());
    click(cx, "text-shortcut-context-0");
    assert_eq!(
        saved(cx),
        "$ sheprd chat once --model sonnet --context prompt --prompt 'Update the changelog'"
    );
    // The chat's own agent again: words, as any other shortcut.
    click(cx, "text-shortcut-edit-2");
    click(cx, "text-shortcut-answered-0");
    assert!(cx.debug_bounds("text-shortcut-once").is_none());
    assert_eq!(saved(cx), "Update the changelog");
}
