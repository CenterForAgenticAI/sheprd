//! Moves of a workspace whose terminal runs a Sheprd chat, with a stand-in
//! `sheprd-acp` that answers what each home's files say.

use super::*;
use sheprd_chat_protocol::Agent;

const THREAD: &str = "6f1c2b0e-3a4d-4e5f-8a9b-0c1d2e3f4a5b";
pub(super) const ENDPOINT: &str = "cb957801fc8043e793ea58ff40fc18b1";

const CHAT: &str = r#"#!/bin/sh
set -eu
case "$1" in
  --help) echo 'sheprd-acp chat-import THREAD FOLDER'; [ -f "$HOME/older" ] || printf 'chat-tell\nchat-moved\n';;
  chat-moved) printf '%s' "$2" > "$HOME/moved";;
  chat-tell) printf '%s\n' "$2 $3" >> "$HOME/told"; cat > "$HOME/news"; [ -f "$HOME/answered" ] || { : > "$HOME/answered"; exit 1; };;
  chat-state) cat "$HOME/state";;
  chat-export)
    cat "$HOME/thread"
    [ ! -f "$HOME/state-after" ] || cp "$HOME/state-after" "$HOME/state"
    ;;
  chat-import) [ ! -f "$HOME/locked" ] || exit 1; [ "$2" = "$(cat "$HOME/thread-id")" ]; printf '%s' "$3" > "$HOME/imported-to"; cat > "$HOME/imported";;
  *) exit 2;;
esac
"#;

pub(super) fn state(idle: bool, last: u64) -> String {
    serde_json::json!({
        "agent": "codex", "idle": idle, "last": last, "session": "session-1", "thread": THREAD,
    })
    .to_string()
}

/// A chat with Codex in the source's terminal, and in the one the
/// destination starts.
pub(super) fn chat(source: &Path, destination: &Path) {
    // Git and chats both name the checkout by its physical path.
    let repo = source.join("repo").canonicalize().unwrap();
    let terminal = serde_json::json!({
        "pid": 1, "cwd": repo, "labels": {"acp": ENDPOINT},
        "foreground": {
            "pid": 42, "cwd": repo,
            "argv": ["/apps/sheprd-acp", "codex", "--", format!("--add-dir={}/docs", repo.display())],
        },
        "status": {"app": "herdr-acp", "state": "idle"},
    });
    write(&source.join("get-t1"), terminal.to_string());
    write(&destination.join("agent"), terminal.to_string());
    write(
        &source.join("thread"),
        format!(
            "{{\"record\":\"{0}\"}}\n{{\"text\":\"edited {0}/README\"}}\n",
            repo.display()
        ),
    );
    for home in [source, destination] {
        script(home, "sheprd-acp", CHAT);
        write(&home.join("state"), state(true, 7));
        write(&home.join("thread-id"), THREAD);
    }
}

pub(super) fn start(fixture: &Fixture) -> Result<Outcome> {
    run(
        &fixture.source,
        &fixture.destination,
        &fixture.review,
        |_| {},
        |_| Ok(()),
        &AtomicBool::new(false),
    )
}

fn sent(fixture: &Fixture) -> String {
    fs::read_to_string(fixture.destination_home.join("calls")).unwrap()
}

#[test]
fn a_chat_moves_with_its_thread_and_session() {
    let fixture = Fixture::prepared(chat).unwrap();
    assert_eq!(
        fixture.review.panes().next().unwrap().action,
        Action::ResumeChat(Agent::Codex)
    );
    let outcome = start(&fixture).unwrap();
    assert!(outcome.source_retired, "{:?}", outcome.warnings);
    assert!(fixture.source_stopped());
    let moved = fs::read_to_string(fixture.source_home.join("moved"));
    assert_eq!(moved.unwrap(), ENDPOINT, "it was told that it moved");

    let Landed::New { checkout, .. } = &outcome.workspace else {
        panic!("expected a new worktree");
    };
    let home = &fixture.destination_home;
    let read = |name: &str| fs::read_to_string(home.join(name)).unwrap();
    assert_eq!(read("imported-to"), *checkout);
    // The record keeps its line; the transcript's paths follow the checkout.
    assert_eq!(
        read("imported"),
        format!(
            "{{\"record\":\"{}\"}}\n{{\"text\":\"edited {checkout}/README\"}}\n",
            fixture.review.checkout
        )
    );
    assert!(
        home.join(".codex/sessions/2026/11/11/rollout-date-session-1.jsonl")
            .is_file()
    );
    let sent = sent(&fixture);
    assert!(
        sent.contains(&format!(
            "/sheprd-acp --resume session-1 --thread {THREAD} codex -- --add-dir={checkout}/docs"
        )),
        "{sent}"
    );
}

#[test]
fn a_working_chat_stays_and_nothing_is_copied() {
    let fixture = Fixture::prepared(chat).unwrap();
    write(&fixture.source_home.join("state"), state(false, 7));
    assert!(matches!(start(&fixture), Err(Error::SessionAgentWorking)));
    assert!(!fixture.source_stopped());
    assert!(!fixture.destination_home.join("imported").exists());
}

#[test]
fn a_chat_that_went_on_while_it_was_copied_stays() {
    let fixture = Fixture::prepared(chat).unwrap();
    write(&fixture.source_home.join("state-after"), state(true, 9));
    assert!(matches!(start(&fixture), Err(Error::SourceSessionChanged)));
    assert!(!fixture.source_stopped());
    assert!(fixture.destination_stopped());
}

#[test]
fn a_chat_open_on_the_destination_keeps_its_session() {
    let fixture = Fixture::prepared(chat).unwrap();
    let home = &fixture.destination_home;
    write(&home.join("locked"), "");
    assert!(start(&fixture).is_err());
    assert!(!fixture.source_stopped());
    assert!(!home.join(".codex/sessions").exists());
}

#[test]
fn a_destination_whose_sheprd_cannot_take_a_chat_is_refused_at_review() {
    let refused = Fixture::prepared(|source, destination| {
        chat(source, destination);
        script(destination, "sheprd-acp", "#!/bin/sh\necho 'older help'\n");
    });
    assert!(matches!(
        refused.map(drop),
        Err(Error::ChatProgramMissing { host }) if host == "Destination"
    ));
}

#[test]
fn a_chat_without_history_starts_afresh() {
    let fixture = Fixture::prepared(|source, destination| {
        chat(source, destination);
        write(&source.join("state"), r#"{"agent":null,"idle":true}"#);
    })
    .unwrap();
    assert_eq!(
        fixture.review.panes().next().unwrap().action,
        Action::NewChat(Agent::Codex)
    );
    start(&fixture).unwrap();
    assert!(fixture.source_stopped());
    let sent = sent(&fixture);
    assert!(sent.contains("/sheprd-acp codex"), "{sent}");
    assert!(!sent.contains("--resume"), "{sent}");
}
