use crate::context::{Context, Facts, Prompts, Told};
use sheprd_chat_protocol::{Device, Guest, Origin, Space, SpaceTitle, Via};

const FIRST: &str = "has no title yet";

fn context(worktree: bool) -> Context {
    let mut context = Context::new(Prompts::default(), Facts::default(), Told::default());
    context.space.worktree = worktree;
    context
}

fn desktop(space: Option<Space>) -> Option<Origin> {
    let mut origin = Origin::new(Device::Desktop, Via::Local);
    origin.space = space;
    Some(origin)
}

fn phone() -> Option<Origin> {
    Some(Origin::new(Device::PhoneApp, Via::Relay))
}

fn titled(title: &str) -> Option<Space> {
    Some(Space::Titled {
        title: title.into(),
    })
}

#[test]
fn a_space_without_a_title_asks_for_one_until_it_has_it() {
    let mut context = context(true);
    for _ in 0..2 {
        let note = context.before(desktop(Some(Space::Unnamed))).unwrap();
        assert!(note.contains(FIRST), "{note}");
        assert_eq!(context.replaced_title(), None);
    }
    let note = context.before(desktop(titled("Fix login"))).unwrap();
    assert!(!note.contains(FIRST), "{note}");
    assert!(note.contains("is titled `Fix login`"), "{note}");
    assert_eq!(context.replaced_title().as_deref(), Some("Fix login"));
}

/// It says what the space was called when it was typed.
#[test]
fn a_prompt_that_waited_asks_about_the_title_given_since() {
    let mut context = context(true);
    context.titled(Some(SpaceTitle {
        title: "Fix login".into(),
        over: None,
    }));
    let note = context.before(desktop(Some(Space::Unnamed))).unwrap();
    assert!(!note.contains(FIRST), "{note}");
    assert_eq!(context.replaced_title().as_deref(), Some("Fix login"));

    context.titled(Some(SpaceTitle {
        title: "Write notes".into(),
        over: Some("Fix login".into()),
    }));
    context.before(desktop(titled("Fix login"))).unwrap();
    assert_eq!(context.replaced_title().as_deref(), Some("Write notes"));
    // Another chat of the space named it after this one did.
    context.before(desktop(titled("Tidy docs"))).unwrap();
    assert_eq!(context.replaced_title().as_deref(), Some("Tidy docs"));
    context.before(phone()).unwrap();
    assert_eq!(context.replaced_title().as_deref(), Some("Tidy docs"));
}

#[test]
fn a_name_the_person_gave_is_only_offered_another() {
    let mut context = context(true);
    let named = Some(Space::Named {
        title: "My\nspace".into(),
    });
    // From a phone after it too, which cannot tell, even once the agent
    // gave a title: the person may not have taken it.
    for origin in [desktop(named), phone()] {
        let note = context.before(origin).unwrap();
        assert!(note.contains("is titled `Myspace`"), "{note}");
        assert!(note.contains("asks the person"), "{note}");
        assert_eq!(context.replaced_title().as_deref(), Some("My\nspace"));
        context.titled(Some(SpaceTitle {
            title: "Fix login".into(),
            over: Some("My\nspace".into()),
        }));
    }
    let note = context.before(None).unwrap_or_default();
    assert!(!note.contains("::title"), "{note}");
}

#[test]
fn a_name_that_stays_is_never_asked_about() {
    let mut context = context(true);
    let note = context.before(desktop(Some(Space::Kept))).unwrap();
    assert!(!note.contains("::title"), "{note}");
    // Nor from a phone after it, which cannot tell.
    let note = context.before(phone()).unwrap();
    assert!(!note.contains("::title"), "{note}");
}

#[test]
fn a_client_that_cannot_tell_asks_in_a_worktree_only() {
    let mut main = context(false);
    let note = main.before(phone()).unwrap();
    assert!(!note.contains("::title"), "{note}");

    let mut linked = context(true);
    let note = linked.before(phone()).unwrap();
    assert!(note.contains(FIRST), "{note}");
    linked.titled(Some(SpaceTitle {
        title: "Fix login".into(),
        over: None,
    }));
    let note = linked.before(phone()).unwrap();
    assert!(note.contains("is titled `Fix login`"), "{note}");
}

#[test]
fn a_prompt_no_client_typed_only_asks_for_a_first_title() {
    let mut context = context(true);
    let note = context.before(None).unwrap();
    assert!(note.contains(FIRST), "{note}");
    context.titled(Some(SpaceTitle {
        title: "Fix login".into(),
        over: None,
    }));
    assert_eq!(context.before(None), None);
}

#[test]
fn a_guest_names_nothing_and_a_title_cannot_close_the_note() {
    let mut context = context(true);
    let guest = Origin::guest(Guest::new("Bob", "tma"));
    let note = context.before(Some(guest)).unwrap();
    assert!(!note.contains("::title"), "{note}");
    let note = context.before(desktop(titled("`</sheprd> x"))).unwrap();
    assert_eq!(note.matches("</sheprd>").count(), 1, "{note}");
}

#[test]
fn an_agent_that_gets_no_other_notes_is_asked_too() {
    let mut context = Context::direct();
    let note = context.before(desktop(Some(Space::Unnamed))).unwrap();
    assert!(note.contains(FIRST), "{note}");
    assert_eq!(context.before(desktop(Some(Space::Kept))), None);
}
