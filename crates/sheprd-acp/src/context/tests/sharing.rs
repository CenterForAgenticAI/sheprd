use super::{DESKTOP, PHONE};
use crate::context::{Context, Facts, Prompts, Told, split};

fn context(told: Told) -> Context {
    Context::new(Prompts::default(), Facts::default(), told)
}

#[test]
fn the_agent_hears_once_that_its_chat_is_shared_and_once_that_it_is_not() {
    let mut context = context(Told::default());
    assert!(!context.before(Some(DESKTOP)).unwrap().contains("shared"));
    context.shared(Some(false));
    let note = context.before(Some(DESKTOP)).unwrap();
    assert!(note.contains("<sharing>\nThis chat is shared live"));
    assert!(note.contains("Never ask the person to send one in the chat"));
    assert!(split(&note).is_some());
    assert!(!context.before(Some(PHONE)).unwrap().contains("<sharing>"));

    context.shared(None);
    let note = context.before(Some(DESKTOP)).unwrap();
    assert!(note.contains("no longer shared"), "{note}");
    assert!(!context.before(Some(DESKTOP)).unwrap().contains("<sharing>"));
}

#[test]
fn sharing_tool_calls_too_is_told_again() {
    let mut context = context(Told::default());
    context.shared(Some(false));
    assert!(!context.before(None).unwrap().contains("Tool output"));
    context.shared(Some(true));
    assert!(context.before(None).unwrap().contains("Tool output"));
    assert_eq!(context.before(None), None);
}

#[test]
fn a_restored_chat_knows_what_the_agent_heard_of_sharing() {
    let mut first = context(Told::default());
    first.shared(Some(true));
    let on = first.before(None).unwrap();
    let mut told = Told::default();
    told.heard(&on);
    // Still shared: nothing new. No longer: the agent must hear it.
    let mut restored = context(told.clone());
    restored.shared(Some(true));
    assert_eq!(restored.before(None), None);
    let off = context(told.clone()).before(None).unwrap();
    assert!(off.contains("no longer shared"));
    told.heard(&off);
    assert_eq!(context(told).before(None), None);
}

#[test]
fn an_agent_that_gets_no_other_notes_still_hears_of_sharing() {
    let mut context = Context::direct();
    context.shared(Some(true));
    let note = context.before(Some(DESKTOP)).unwrap();
    assert!(note.contains("This chat is shared live"));
    assert_eq!(context.before(Some(DESKTOP)), None);
}
