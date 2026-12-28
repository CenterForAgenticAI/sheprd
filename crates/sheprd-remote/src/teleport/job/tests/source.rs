//! What somebody starts or changes in the source while its work moves.

use super::*;
use crate::teleport::tmux::tests::{SHELL, fake_tmux};
use std::cell::Cell;

/// A change somebody makes in the source, and what to call it.
type Change = (&'static str, fn(&Path));

fn terminal(id: &str) -> Panes {
    Panes::single(sheprd_backend::TerminalId::new(id).unwrap())
}

fn at_prompt() -> String {
    r#"{"pid":3,"state":"live","foreground":{"pid":3,"argv":["/bin/zsh","-l"]}}"#.into()
}

fn running() -> String {
    r#"{"pid":3,"state":"live","foreground":{"pid":9,"argv":["make","deploy"]}}"#.into()
}

/// Codex in one tab, and in another `t3`, which reads as `shell`.
fn beside_a_shell(shell: &str) -> Result<Fixture> {
    Fixture::adjusted(
        |source, _| write(&source.join("get-t3"), shell),
        |source| source.core_tabs.push(terminal("t3")),
    )
}

/// The move, with `during` run at each step and `committed` once its arrival
/// is recorded. Also whether it got that far.
fn moved(
    fixture: &Fixture,
    during: impl FnMut(Step),
    committed: impl FnOnce(),
) -> (Result<Outcome>, bool) {
    let recorded = Cell::new(false);
    let result = run(
        &fixture.source,
        &fixture.destination,
        &fixture.review,
        during,
        |_| {
            recorded.set(true);
            committed();
            Ok(())
        },
        &AtomicBool::new(false),
    );
    (result, recorded.get())
}

/// The move with `change` made while the work is copied.
fn changed_before(fixture: &Fixture, change: impl Fn()) -> Error {
    let during = |step| {
        if step == Step::Transfer {
            change();
        }
    };
    let (result, recorded) = moved(fixture, during, || {});
    assert!(!recorded, "nothing may arrive");
    assert!(ended(fixture).is_empty(), "the source keeps running");
    assert!(fixture.destination_stopped());
    result.unwrap_err()
}

/// Why the source stayed open, with `change` made after the arrival.
fn changed_after(fixture: &Fixture, change: impl FnOnce()) -> Error {
    let (result, _) = moved(fixture, |_| {}, change);
    let mut outcome = result.unwrap();
    assert!(!outcome.source_retired);
    assert!(ended(fixture).is_empty(), "the source keeps running");
    match outcome.warnings.pop() {
        Some(Warning::SourcePaneOpen { source }) => source,
        other => panic!("expected an open source: {other:?}"),
    }
}

/// The calls that ended something in the source.
fn ended(fixture: &Fixture) -> Vec<String> {
    fs::read_to_string(fixture.source_home.join("calls"))
        .unwrap_or_default()
        .lines()
        .filter(|call| call.starts_with("kill") || call.starts_with("tab close"))
        .map(str::to_owned)
        .collect()
}

#[test]
fn a_source_nobody_touches_moves_even_with_new_file_times() {
    let fixture = beside_a_shell(&at_prompt()).unwrap();
    let repo = fixture.source_home.join("repo");
    write(&repo.join("README"), "edited\n");
    write(&repo.join("new"), "untracked\n");
    let touch = || {
        for (file, text) in [("README", "edited\n"), ("new", "untracked\n")] {
            fs::remove_file(repo.join(file)).unwrap();
            write(&repo.join(file), text);
            let later = std::time::SystemTime::now() + Duration::from_secs(90);
            let file = fs::File::options().write(true).open(repo.join(file));
            file.unwrap().set_modified(later).unwrap();
        }
    };
    let during = |step| {
        if step == Step::Transfer {
            touch();
        }
    };
    let (result, _) = moved(&fixture, during, touch);
    let outcome = result.unwrap();
    assert!(outcome.source_retired, "{:?}", outcome.warnings);
    assert_eq!(ended(&fixture), ["kill --json t1", "kill --json t3"]);
}

#[test]
fn a_command_started_in_an_idle_shell_stays_with_its_source() {
    let fixture = beside_a_shell(&at_prompt()).unwrap();
    let start = || write(&fixture.source_home.join("get-t3"), running());
    let error = changed_before(&fixture, start);
    assert!(matches!(error, Error::SourceSessionChanged), "{error:?}");

    let fixture = beside_a_shell(&at_prompt()).unwrap();
    let start = || write(&fixture.source_home.join("get-t3"), running());
    let error = changed_after(&fixture, start);
    assert!(matches!(error, Error::SourceSessionChanged), "{error:?}");

    // One that can no longer be read may run anything.
    let fixture = beside_a_shell(&at_prompt()).unwrap();
    let start = || write(&fixture.source_home.join("get-t3"), r#"{"pid":3}"#);
    let error = changed_after(&fixture, start);
    assert!(matches!(error, Error::SourceSessionChanged), "{error:?}");
}

#[test]
fn a_shell_closed_during_the_move_holds_nothing_back() {
    let fixture = beside_a_shell(&at_prompt()).unwrap();
    let close = || fs::remove_file(fixture.source_home.join("get-t3")).unwrap();
    let (result, _) = moved(&fixture, |_| {}, close);
    assert!(result.unwrap().source_retired);
}

#[test]
fn a_command_started_in_a_tmux_shell_is_seen() {
    let fixture = Fixture::adjusted(
        |source, destination| {
            fake_tmux(source);
            fake_tmux(destination);
        },
        |source| source.core_tabs.push(terminal(SHELL)),
    )
    .unwrap();
    let check = || confirm::programs(&fixture.source, &fixture.review, &AtomicBool::new(false));
    check().unwrap();
    write(&fixture.source_home.join("claude-front"), "");
    assert!(matches!(check(), Err(Error::SourceSessionChanged)));
}

#[test]
fn a_checkout_changed_during_the_move_stays_with_its_source() {
    let changes: [Change; 5] = [
        ("edit", |repo| write(&repo.join("README"), "edited\n")),
        ("untracked", |repo| write(&repo.join("new"), "")),
        ("staged", |repo| {
            write(&repo.join("README"), "edited\n");
            git(repo, &["add", "README"]);
            write(&repo.join("README"), "base\n");
        }),
        ("commit", |repo| {
            git(repo, &["commit", "-q", "--allow-empty", "-m", "more"]);
        }),
        ("branch", |repo| {
            git(repo, &["switch", "-q", "-c", "another"]);
        }),
    ];
    for (name, change) in changes {
        let fixture = Fixture::new();
        let repo = fixture.source_home.join("repo");
        let error = changed_before(&fixture, || change(&repo));
        assert!(matches!(error, Error::SourceMoved), "{name}: {error:?}");
    }
    // The same comparison decides once the arrival is recorded.
    let fixture = Fixture::new();
    let readme = fixture.source_home.join("repo/README");
    let error = changed_after(&fixture, || write(&readme, "edited\n"));
    assert!(matches!(error, Error::SourceMoved), "{error:?}");
}

#[test]
fn the_notes_a_handoff_asks_for_do_not_count_as_changes() {
    let handoff = || {
        let fixture = Fixture::prepared(|source, _| {
            // No session to resume, so Codex is asked for a note.
            fs::remove_file(source.join("binding-t1")).unwrap();
        })
        .unwrap();
        let Action::Handoff { note, .. } = &fixture.review.panes().next().unwrap().action else {
            panic!("expected a handoff");
        };
        let note = fixture.source_home.join("repo").join(note);
        (fixture, note)
    };
    let (fixture, note) = handoff();
    let during = |step| match step {
        Step::Handoff => write(&note, "draft\n"),
        // Codex took longer than the move waited.
        Step::Transfer => write(&note, "finished\n"),
        _ => {}
    };
    let (result, _) = moved(&fixture, during, || {});
    let outcome = result.unwrap();
    assert!(outcome.source_retired, "{:?}", outcome.warnings);
    let Landed::New { checkout, .. } = &outcome.workspace else {
        panic!("expected a new worktree");
    };
    let arrived = Path::new(checkout).join(".herdr/teleport/handoff-1.md");
    assert_eq!(fs::read_to_string(arrived).unwrap(), "draft\n");

    // Anything else beside the note does.
    let (fixture, note) = handoff();
    let error = changed_before(&fixture, || write(&note.with_file_name("other"), "mine\n"));
    assert!(matches!(error, Error::SourceMoved), "{error:?}");
}

#[test]
fn an_app_terminal_that_cannot_be_read_is_not_an_idle_shell() {
    for unread in [
        r#"{"pid":3,"state":"live","foreground":null}"#,
        r#"{"pid":3,"state":"live","foreground":{"pid":9,"argv":[]}}"#,
    ] {
        let error = beside_a_shell(unread).map(drop).unwrap_err();
        assert!(
            matches!(
                error,
                Error::Decode {
                    step: Step::Review,
                    ..
                }
            ),
            "{error:?}"
        );
    }
    // One that ended runs nothing.
    let ended = beside_a_shell(r#"{"state":"finished","foreground":null}"#).unwrap();
    assert_eq!(ended.review.panes().nth(1).unwrap().work, Work::Shell);
}

const HERDR: &str = r#"#!/bin/sh
set -eu
printf '%s\n' "$*" >> "$HOME/calls"
case "$1 $2" in
  "api snapshot") cat "$HOME/snapshot";;
  "pane process-info") cat "$HOME/process-$4";;
  "tab create"|"tab close") echo '{"result":{}}';;
  *) exit 2;;
esac
"#;

/// Herdr 1's workspace with `panes`, each in a tab of its own.
fn snapshot(home: &Path, panes: &[&str]) {
    let checkout = home.join("repo").canonicalize().unwrap();
    let tab = |pane: &&str| serde_json::json!({"tab_id": format!("tab-{pane}"), "workspace_id": "source-space"});
    let pane = |pane: &&str| serde_json::json!({"pane_id": pane, "tab_id": format!("tab-{pane}"), "cwd": checkout});
    let snapshot = serde_json::json!({"result": {"snapshot": {
        "workspaces": [{"workspace_id": "source-space", "worktree": {
            "repo_key": checkout.join(".git"), "repo_name": "repo", "repo_root": checkout,
            "checkout_path": checkout, "is_linked_worktree": true,
        }}],
        "tabs": panes.iter().map(tab).collect::<Vec<_>>(),
        "panes": panes.iter().map(pane).collect::<Vec<_>>(),
    }}});
    write(&home.join("snapshot"), snapshot.to_string());
}

fn process(home: &Path, group: serde_json::Value) {
    let info = serde_json::json!({"result": {"process_info": {
        "shell_pid": 3, "foreground_process_group_id": group,
        "foreground_processes": [{"pid": 9, "argv": ["make", "deploy"], "cwd": null}],
    }}});
    write(&home.join("process-p1"), info.to_string());
}

/// A Herdr 1 workspace whose one pane reports `group` in the foreground; its
/// shell is 3.
fn in_herdr1(group: Option<serde_json::Value>) -> Result<Fixture> {
    Fixture::adjusted(
        |home, _| {
            script(home, "herdr", HERDR);
            snapshot(home, &["p1"]);
            if let Some(group) = group {
                process(home, group);
            }
        },
        |source| {
            source.keeping = Keeping::Herdr1;
            source.core_tabs.clear();
        },
    )
}

#[test]
fn a_herdr_1_workspace_retires_only_as_it_was_reviewed() {
    let idle = || in_herdr1(Some(3.into())).unwrap();
    let fixture = idle();
    let (result, _) = moved(&fixture, |_| {}, || {});
    let outcome = result.unwrap();
    assert!(outcome.source_retired, "{:?}", outcome.warnings);
    assert_eq!(ended(&fixture), ["tab close tab-p1"]);

    let changes: [Change; 2] = [
        ("command", |home| process(home, 9.into())),
        ("new tab", |home| snapshot(home, &["p1", "p2"])),
    ];
    for (name, change) in changes {
        let fixture = idle();
        let error = changed_before(&fixture, || change(&fixture.source_home));
        assert!(
            matches!(error, Error::SourceSessionChanged),
            "{name}: {error:?}"
        );
        let fixture = idle();
        let error = changed_after(&fixture, || change(&fixture.source_home));
        assert!(
            matches!(error, Error::SourceSessionChanged),
            "{name}: {error:?}"
        );
    }
}

#[test]
fn a_herdr_1_pane_that_cannot_be_read_is_not_an_idle_shell() {
    // No answer at all, and one without the foreground program.
    for group in [None, Some(serde_json::Value::Null)] {
        let error = in_herdr1(group).map(drop).unwrap_err();
        assert!(
            matches!(
                error,
                Error::Decode {
                    step: Step::Review,
                    ..
                }
            ),
            "{error:?}"
        );
    }
}
