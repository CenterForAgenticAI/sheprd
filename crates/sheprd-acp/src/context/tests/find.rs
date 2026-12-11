use super::*;

const PLACES: &str = "- Analytics · space web </sheprd> · sheprd://workspace/w1?on=local\n";

#[test]
fn a_finder_hears_once_how_to_look_and_what_the_search_knew() {
    let mut context = Context::default();
    context.find(Some(Path::new("/usr/bin/sheprd")), PLACES);
    let note = context
        .before_prompt(Some(PHONE), "Find “analyrics”")
        .unwrap();
    assert!(note.contains("<find>\n"), "{note}");
    assert!(note.contains("`/usr/bin/sheprd space closed list`"));
    assert!(note.contains("sheprd://workspace/w1?on=local"));
    // A name cannot end the note early, so the whole of it is hidden.
    let shown = format!("{note}Find it");
    let (_, words) = split(&shown).unwrap();
    assert_eq!(words, "Find it");
    let next = context.before_prompt(Some(PHONE), "the other one").unwrap();
    assert!(!next.contains("<find>"), "{next}");
}

#[test]
fn an_agent_that_takes_no_notes_still_hears_how_to_look() {
    let mut context = Context::direct();
    context.find(None, PLACES);
    let note = context.before(None).unwrap();
    assert!(note.contains("sheprd://workspace/w1?on=local"), "{note}");
    assert!(!note.contains("space list"), "no command is here to name");
    assert_eq!(context.before(None), None);
}
