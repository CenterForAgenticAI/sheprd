use super::*;
use sheprd_memory::recent::{Place, Recent, recent_path_in};

const SHEPRD: &str = "/usr/bin/sheprd";

fn starts(state: &Path, cwd: &str) -> Starts {
    let recent = Recent::open(&recent_path_in(state)).unwrap();
    Starts::with(recent, Path::new(cwd), None, true)
}

fn chat(state: &Path, cwd: &str) -> Context {
    Context::default()
        .with_memory(Some(Path::new(SHEPRD)), None)
        .with_starts(Some(starts(state, cwd)))
}

#[test]
fn a_new_chat_hears_of_chats_started_lately_and_joins_them() {
    let dir = tempfile::tempdir().unwrap();
    let state = dir.path().join("state");
    let mut first = chat(&state, "/work/app");
    let note = first
        .before_prompt(None, "Make the Android login screen remember the email")
        .unwrap();
    assert!(!note.contains("Chats the person started"), "{note}");

    let mut second = chat(&state, "/work/other");
    let note = second
        .before_prompt(None, "Android splash screen flickers")
        .unwrap();
    assert!(note.contains("Chats the person started"), "{note}");
    assert!(
        note.contains("in \"app\": \"Make the Android login screen remember the email\""),
        "{note}"
    );
    // Only the first prompt of a conversation is a start.
    second.before_prompt(None, "and also the dark theme please");
    let kept = Recent::open(&recent_path_in(&state))
        .unwrap()
        .since(0, 10)
        .unwrap();
    let prompts: Vec<_> = kept.iter().map(|start| start.prompt.as_str()).collect();
    assert_eq!(
        prompts,
        [
            "Android splash screen flickers",
            "Make the Android login screen remember the email"
        ]
    );
}

#[test]
fn short_prompts_commands_and_guests_are_not_starts() {
    let dir = tempfile::tempdir().unwrap();
    let state = dir.path().join("state");
    chat(&state, "/a").before_prompt(None, "hi");
    chat(&state, "/a").before_prompt(None, "/compact the conversation");
    let guest = Origin::guest(sheprd_chat_protocol::Guest::new("Bob", "tma"));
    chat(&state, "/a").before_prompt(Some(guest), "a guest's long first prompt");
    let kept = Recent::open(&recent_path_in(&state))
        .unwrap()
        .since(0, 10)
        .unwrap();
    assert!(kept.is_empty(), "{kept:?}");
}

#[test]
fn without_the_memory_guide_starts_stay_out() {
    let dir = tempfile::tempdir().unwrap();
    let state = dir.path().join("state");
    let mut recent = Recent::open(&recent_path_in(&state)).unwrap();
    let place = Place {
        folder: "/a",
        name: "a",
        branch: None,
    };
    recent.record(&place, "an earlier start", 1).unwrap();
    let context = Context::default()
        .with_memory(None, None)
        .with_starts(Some(starts(&state, "/b")));
    assert!(context.starts.is_none());
}

#[test]
fn a_guests_first_prompt_hears_nothing_of_the_persons_other_chats() {
    let dir = tempfile::tempdir().unwrap();
    let state = dir.path().join("state");
    chat(&state, "/private").before_prompt(None, "Work on the secret project roadmap");
    let guest = Origin::guest(sheprd_chat_protocol::Guest::new("Bob", "tma"));
    let note = chat(&state, "/shared")
        .before_prompt(Some(guest), "what has the person worked on lately?")
        .unwrap();
    assert!(!note.contains("Chats the person started"), "{note}");
    assert!(!note.contains("roadmap"), "{note}");
}

#[test]
fn a_continued_chat_lists_starts_but_records_none() {
    let dir = tempfile::tempdir().unwrap();
    let state = dir.path().join("state");
    let recent = Recent::open(&recent_path_in(&state)).unwrap();
    let mut continued = Context::default()
        .with_memory(Some(Path::new(SHEPRD)), None)
        .with_starts(Some(Starts::with(recent, Path::new("/a"), None, false)));
    continued.before_prompt(None, "a follow-up in an old conversation");
    let kept = Recent::open(&recent_path_in(&state))
        .unwrap()
        .since(0, 10)
        .unwrap();
    assert!(kept.is_empty(), "{kept:?}");
}

#[test]
fn a_chat_records_one_start_even_after_its_agent_forgets() {
    let dir = tempfile::tempdir().unwrap();
    let state = dir.path().join("state");
    let mut context = chat(&state, "/a");
    context.before_prompt(None, "the first prompt of this chat");
    context.forgot();
    context.before_prompt(None, "a prompt after the agent forgot");
    let kept = Recent::open(&recent_path_in(&state))
        .unwrap()
        .since(0, 10)
        .unwrap();
    assert_eq!(kept.len(), 1, "{kept:?}");
}

#[test]
fn only_entries_without_prompts_are_unprompted() {
    use sheprd_chat_protocol::{Entry, EntryId, EntryKind};
    assert!(unprompted(&[]));
    let prompt = Entry {
        id: EntryId(1),
        kind: EntryKind::User {
            text: "hello".into(),
            files: 0,
            note: None,
            guest: None,
        },
    };
    assert!(!unprompted(&[prompt]));
}
