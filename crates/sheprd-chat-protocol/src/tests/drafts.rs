use serde_json::json;

use super::*;

fn draft(text: &str, editor: EditorId) -> Draft {
    Draft {
        text: text.to_owned(),
        editor,
    }
}

fn sent(command: Option<Command>) -> Option<String> {
    match command? {
        Command::SetDraft { text, .. } => Some(text),
        other => panic!("not a draft: {other:?}"),
    }
}

#[test]
fn drafts_travel_as_documented() {
    let editor = EditorId(uuid::Uuid::nil());
    assert_eq!(
        serde_json::to_value(Command::SetDraft {
            text: "half".into(),
            editor,
        })
        .unwrap(),
        json!({"command": "set_draft", "text": "half", "editor": "00000000-0000-0000-0000-000000000000"})
    );
    let discard = Command::DiscardLaunchDraft { editor };
    let wire = serde_json::to_value(&discard).unwrap();
    assert_eq!(
        wire,
        json!({"command": "discard_launch_draft", "editor": editor})
    );
    assert_eq!(serde_json::from_value::<Command>(wire).unwrap(), discard);
    let change = Change::Draft {
        draft: draft("half", editor),
    };
    assert_eq!(
        serde_json::to_value(&change).unwrap(),
        json!({"change": "draft", "draft": {"text": "half", "editor": "00000000-0000-0000-0000-000000000000"}})
    );
    let mut transcript = Transcript::new("Claude");
    assert!(
        serde_json::to_value(&transcript)
            .unwrap()
            .get("draft")
            .is_none()
    );
    transcript.apply(&change).unwrap();
    assert_eq!(transcript.draft, Some(draft("half", editor)));
    // A greeting without the flag reads drafts only by revision.
    let hello: ClientMessage = serde_json::from_value(json!({
        "type": "hello", "client": "remote", "revision": 4, "version": VERSION,
    }))
    .unwrap();
    assert!(matches!(hello, ClientMessage::Hello { drafts: false, .. }));
}

#[test]
fn a_program_without_drafts_is_never_sent_one() {
    let mut sync = DraftSync::new();
    assert_eq!(sync.observe(None, "typed"), None);
    assert_eq!(sync.edited("typed"), None);
}

#[test]
fn a_draft_begun_elsewhere_fills_the_composer() {
    let phone = EditorId::random();
    let mut sync = DraftSync::new();
    sync.restored("restored");
    // The shared draft wins over one restored here.
    assert_eq!(
        sync.observe(Some(&draft("from the desk", phone)), "restored"),
        Some("from the desk".into())
    );
    // Taken text is not sent back.
    assert_eq!(sync.edited("from the desk"), None);
    assert_eq!(
        sync.observe(Some(&draft("from the desk, more", phone)), "from the desk"),
        Some("from the desk, more".into())
    );
    // Sending empties the composer, and that clears the draft.
    assert_eq!(sent(sync.edited("")), Some(String::new()));
}

#[test]
fn a_restored_draft_is_shared_when_the_program_holds_none() {
    let mut sync = DraftSync::new();
    assert_eq!(sync.observe(Some(&Draft::default()), "restored"), None);
    assert_eq!(sent(sync.edited("restored")), Some("restored".into()));
    // An empty composer has nothing to tell an empty program.
    let mut sync = DraftSync::new();
    assert_eq!(sync.observe(Some(&Draft::default()), ""), None);
    assert_eq!(sync.edited(""), None);
}

#[test]
fn a_cleared_draft_clears_a_restored_one_but_a_new_program_does_not() {
    let phone = EditorId::random();
    let mut sync = DraftSync::new();
    sync.restored("kept");
    // The phone sent what the desk had kept.
    assert_eq!(
        sync.observe(Some(&draft("", phone)), "kept"),
        Some(String::new())
    );
    assert_eq!(sync.edited(""), None);
    // The chat program started again with an empty draft: what the
    // composer holds stays, and is sent to it.
    assert_eq!(
        sync.observe(Some(&draft("typed", phone)), ""),
        Some("typed".into())
    );
    assert_eq!(sync.observe(Some(&Draft::default()), "typed"), None);
    assert_eq!(sent(sync.edited("typed")), Some("typed".into()));
}

#[test]
fn own_edits_coming_back_change_nothing() {
    let mut sync = DraftSync::new();
    sync.observe(Some(&Draft::default()), "");
    let first = sync.edited("ab");
    assert_eq!(sent(first), Some("ab".into()));
    assert_eq!(sent(sync.edited("abc")), Some("abc".into()));
    // The older echo arrives after the newer edit went out.
    assert_eq!(sync.observe(Some(&draft("ab", sync.editor())), "abc"), None);
    assert_eq!(sync.edited("abc"), None);
}

#[test]
fn an_edit_waiting_to_be_sent_wins() {
    let other = EditorId::random();
    let mut sync = DraftSync::new();
    sync.observe(Some(&Draft::default()), "");
    assert_eq!(sent(sync.edited("mine")), Some("mine".into()));
    // Typed more here before the other composer's text came.
    assert_eq!(
        sync.observe(Some(&draft("theirs", other)), "mine, more"),
        None
    );
    assert_eq!(sent(sync.edited("mine, more")), Some("mine, more".into()));
}

#[test]
fn too_long_a_draft_stays_local() {
    let mut sync = DraftSync::new();
    sync.observe(Some(&Draft::default()), "");
    assert_eq!(sync.edited(&"x".repeat(MAX_PROMPT_SIZE + 1)), None);
}

#[test]
fn words_typed_before_the_first_draft_are_not_replaced() {
    let desk = EditorId::random();
    let mut sync = DraftSync::new();
    sync.restored("kept");
    // Typed while the cached transcript showed, before the program's draft.
    assert_eq!(
        sync.observe(Some(&draft("from the desk", desk)), "kept, and more"),
        None
    );
    assert_eq!(
        sent(sync.edited("kept, and more")),
        Some("kept, and more".into())
    );
}

#[test]
fn an_edit_on_its_way_is_not_replaced_and_a_late_one_still_wins() {
    let desk = EditorId::random();
    let mut sync = DraftSync::new();
    sync.observe(Some(&Draft::default()), "");
    assert_eq!(sent(sync.edited("mine")), Some("mine".into()));
    // The desk's draft comes while the edit is on its way: it waits.
    assert_eq!(sync.observe(Some(&draft("theirs", desk)), "mine"), None);
    // Delivered: the desk's draft is weighed again and, as it is the
    // program's latest, taken.
    sync.delivered("mine", true);
    assert_eq!(
        sync.observe(Some(&draft("theirs", desk)), "mine"),
        Some("theirs".into())
    );
    // Its own edit comes back after all: the program holds it, so it wins.
    let mine = draft("mine", sync.editor());
    assert_eq!(sync.observe(Some(&mine), "theirs"), Some("mine".into()));
    assert_eq!(sync.edited("mine"), None);
}

#[test]
fn an_edit_that_did_not_arrive_is_sent_again() {
    let mut sync = DraftSync::new();
    sync.observe(Some(&Draft::default()), "");
    assert_eq!(sent(sync.edited("lost")), Some("lost".into()));
    assert_eq!(sync.edited("lost"), None, "once while on its way");
    sync.delivered("lost", false);
    assert_eq!(sent(sync.edited("lost")), Some("lost".into()));
}
