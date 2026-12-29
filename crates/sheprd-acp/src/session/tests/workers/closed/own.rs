//! What the agent closed or removed itself is no news to it.

use super::*;
use sheprd_chat_protocol::AgentClosed;

/// The agent runs `command`, which `does` this, to its end.
fn runs(harness: &mut Harness, command: &str, does: impl FnOnce()) {
    let call = |status: &str| {
        json!({
            "sessionUpdate": "tool_call", "toolCallId": command, "title": "Shell",
            "kind": "execute", "status": status, "rawInput": {"command": command},
        })
    };
    harness.update(call("in_progress"));
    does();
    harness.update(json!({
        "sessionUpdate": "tool_call_update", "toolCallId": command, "status": "completed",
    }));
}

/// A chat whose agent works.
fn working() -> (Harness, i64) {
    let mut harness = ready();
    let turn = prompt(&mut harness, 0, "clean up");
    (harness, turn)
}

#[test]
fn what_it_removed_stays_no_news_after_another_prompt() {
    let dir = tempfile::tempdir().unwrap();
    let (mut harness, turn) = working();
    let path = worktree(dir.path(), "fix-relay");
    watch(&mut harness, &path);
    let _held = hold(&mut harness, 5, &chat(&path));
    let command = format!("git worktree remove {}", path.display());
    runs(&mut harness, &command, || {
        std::fs::remove_dir_all(&path).unwrap();
    });
    harness.respond(turn, json!({"stopReason": "end_turn"}));
    prompt(&mut harness, 0, "now something else");
    harness.input(Input::Detach(ConnId(5)));
    left(&mut harness, &path);
    poll(&mut harness, LATER);
    poll(&mut harness, MUCH_LATER);
    assert_eq!(woken(&harness), [""; 0]);
}

#[test]
fn spaces_and_panes_it_closed_by_id_are_no_news() {
    for command in [
        "herdr workspace close w3",
        "herdr pane close w3:p7",
        "sheprd space close 'w3' --force",
    ] {
        let dir = tempfile::tempdir().unwrap();
        let (mut harness, _) = working();
        let path = worktree(dir.path(), "fix-relay");
        let mut chat = chat(&path);
        chat.pane = Some("w3:p7".to_owned());
        let _held = hold(&mut harness, 5, &chat);
        if !command.contains("pane") {
            watch(&mut harness, &path);
        }
        runs(&mut harness, command, || {});
        left(&mut harness, &path);
        harness.input(Input::Detach(ConnId(5)));
        poll(&mut harness, Duration::from_secs(7));
        assert_eq!(woken(&harness), [""; 0], "{command}");
    }
}

#[test]
fn a_worktree_it_removed_by_its_space_is_no_news() {
    let dir = tempfile::tempdir().unwrap();
    let (mut harness, _) = working();
    let path = worktree(dir.path(), "fix-relay");
    watch(&mut harness, &path);
    runs(&mut harness, "herdr worktree remove --workspace w3", || {
        std::fs::remove_dir_all(&path).unwrap();
    });
    poll(&mut harness, LATER);
    poll(&mut harness, MUCH_LATER);
    assert_eq!(woken(&harness), [""; 0]);
}

#[test]
fn what_sheprd_closed_for_it_is_no_news() {
    let dir = tempfile::tempdir().unwrap();
    let (mut harness, _) = working();
    let path = worktree(dir.path(), "fix-relay");
    watch(&mut harness, &path);
    let mut first = chat(&path);
    first.pane = Some("core:t7".to_owned());
    let mut second = chat(dir.path());
    second.pane = Some("core:t8".to_owned());
    let _first = hold(&mut harness, 5, &first);
    let _second = hold(&mut harness, 6, &second);
    // Its connection may end before or after `sheprd` says so.
    harness.input(Input::Detach(ConnId(5)));
    let closed = AgentClosed {
        folders: vec![path.clone()],
        panes: vec!["t7".to_owned(), "t8".to_owned()],
    };
    harness.command(9, Command::AgentClosed { closed });
    harness.input(Input::Detach(ConnId(6)));
    left(&mut harness, &path);
    poll(&mut harness, Duration::from_secs(7));
    assert_eq!(woken(&harness), [""; 0]);
}

#[test]
fn a_command_that_only_names_it_hides_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (mut harness, _) = working();
    let path = worktree(dir.path(), "fix-relay");
    watch(&mut harness, &path);
    let _held = hold(&mut harness, 5, &chat(&path));
    runs(&mut harness, "rm notes.txt; git log fix-relay", || {});
    std::fs::remove_dir_all(&path).unwrap();
    harness.input(Input::Detach(ConnId(5)));
    left(&mut harness, &path);
    poll(&mut harness, Duration::from_secs(7));
    assert_eq!(woken(&harness).len(), 1);
}

#[test]
fn a_chat_closed_long_after_it_tried_is_news() {
    let dir = tempfile::tempdir().unwrap();
    let (mut harness, _) = working();
    let chat = chat(dir.path());
    let _first = hold(&mut harness, 5, &chat);
    runs(&mut harness, "herdr pane close p_7", || {});
    // It still runs: the closing failed after all.
    let _second = hold(&mut harness, 6, &chat);
    harness.input(Input::Detach(ConnId(6)));
    poll(&mut harness, Duration::from_secs(7));
    assert_eq!(woken(&harness).len(), 1);
}
