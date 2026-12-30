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
    let command = format!("git worktree remove '{}'", path.display());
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

#[test]
fn a_preview_or_an_unrelated_command_cannot_hide_a_close() {
    for command in [
        "sheprd space close w3 --dry-run",
        "herdr workspace close w4; echo w3",
        "echo herdr workspace close w3",
        "herdr pane close w4:p7 && git log fix-relay",
        "ssh elsewhere herdr workspace close w3",
    ] {
        let dir = tempfile::tempdir().unwrap();
        let (mut harness, _) = working();
        let path = worktree(dir.path(), "fix-relay");
        watch(&mut harness, &path);
        runs(&mut harness, command, || {});
        left(&mut harness, &path);
        poll(&mut harness, Duration::from_secs(7));
        assert_eq!(woken(&harness).len(), 1, "{command}");
    }
}

#[test]
fn a_deletion_during_an_unrelated_command_is_news() {
    let dir = tempfile::tempdir().unwrap();
    let (mut harness, _) = working();
    let path = worktree(dir.path(), "fix-relay");
    watch(&mut harness, &path);
    runs(&mut harness, "rm notes.txt; git log fix-relay", || {
        std::fs::remove_dir_all(&path).unwrap();
    });
    left(&mut harness, &path);
    poll(&mut harness, Duration::from_secs(7));
    assert!(woken(&harness).join("").contains("was deleted"));
}

#[test]
fn a_quoted_worktree_path_in_one_of_several_commands_is_recognized() {
    let dir = tempfile::tempdir().unwrap();
    let (mut harness, _) = working();
    let path = worktree(dir.path(), "fix relay");
    watch(&mut harness, &path);
    let command = format!(
        "git status && git -C /src worktree remove '{}'",
        path.display()
    );
    runs(&mut harness, &command, || {
        std::fs::remove_dir_all(&path).unwrap()
    });
    left(&mut harness, &path);
    poll(&mut harness, Duration::from_secs(7));
    assert!(woken(&harness).is_empty());
}

#[test]
fn an_agent_close_in_either_order_does_not_hide_a_later_reopened_space() {
    for app_first in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let (mut harness, _) = working();
        let path = worktree(dir.path(), "fix-relay");
        watch(&mut harness, &path);
        let close = |harness: &mut Harness, id: &str| {
            harness.command(
                9,
                Command::SpaceLeft {
                    folder: path.clone(),
                    space: Some(id.into()),
                    open: Vec::new(),
                },
            );
        };
        if app_first {
            close(&mut harness, "w3");
        }
        runs(&mut harness, "herdr workspace close w3", || {});
        if !app_first {
            close(&mut harness, "w3");
        }
        poll(&mut harness, Duration::from_secs(7));
        assert!(woken(&harness).is_empty());
        close(&mut harness, "w4");
        poll(&mut harness, Duration::from_secs(70));
        assert_eq!(woken(&harness).len(), 1, "app_first={app_first}");
    }
}

#[test]
fn a_worktree_it_removed_by_a_relative_path_or_in_a_shell_is_no_news() {
    for command in [
        "git worktree remove ../fix-relay",
        "git --git-dir=/repo/.git worktree remove ../fix-relay",
        "git --no-pager --git-dir /repo/.git -c a.b=c worktree remove ../fix-relay",
        "cd /w && rm -rf ./trees/fix-relay/",
        "git worktree remove \"$TREES/fix-relay\"",
        "rm -rf ~/trees/fix-relay",
        "bash -lc 'git status; git worktree remove ../fix-relay'",
        "bash -lc git worktree remove ../fix-relay",
        "/bin/zsh -l -c \"sh -c 'rm -rf ../fix-relay'\"",
    ] {
        let dir = tempfile::tempdir().unwrap();
        let (mut harness, _) = working();
        let trees = dir.path().join("trees");
        std::fs::create_dir(&trees).unwrap();
        let path = worktree(&trees, "fix-relay");
        watch(&mut harness, &path);
        runs(&mut harness, command, || {
            std::fs::remove_dir_all(&path).unwrap();
        });
        left(&mut harness, &path);
        poll(&mut harness, Duration::from_secs(7));
        assert_eq!(woken(&harness), [""; 0], "{command}");
    }
}

#[test]
fn a_removal_of_something_else_hides_no_deletion() {
    for command in [
        "git worktree remove ../fix-relay-2",
        "rm -rf ../other/fix-relay",
        "git --git-dir worktree remove ../fix-relay",
        "git --git-dir",
        "rm -rf ..",
        "rm -rf \"$TREE\"",
        "ssh box bash -lc 'git worktree remove ../fix-relay'",
        "bash -lc 'echo git worktree remove ../fix-relay'",
    ] {
        let dir = tempfile::tempdir().unwrap();
        let (mut harness, _) = working();
        let path = worktree(dir.path(), "fix-relay");
        watch(&mut harness, &path);
        runs(&mut harness, command, || {
            std::fs::remove_dir_all(&path).unwrap();
        });
        left(&mut harness, &path);
        poll(&mut harness, Duration::from_secs(7));
        assert_eq!(woken(&harness).len(), 1, "{command}");
    }
}

#[test]
fn a_space_reopened_after_a_close_no_app_told_of_is_news() {
    let dir = tempfile::tempdir().unwrap();
    let (mut harness, _) = working();
    let path = worktree(dir.path(), "fix-relay");
    watch(&mut harness, &path);
    runs(&mut harness, "herdr workspace close w3", || {});
    // The person closes the space opened there since.
    let command = Command::SpaceLeft {
        folder: path.clone(),
        space: Some("w4".into()),
        open: Vec::new(),
    };
    harness.command(9, command);
    poll(&mut harness, Duration::from_secs(70));
    assert_eq!(woken(&harness).len(), 1);
}
