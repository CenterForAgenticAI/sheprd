use std::process::Command;

/// Runs the shim's `output` on `response` and returns its exit status and
/// what it printed.
fn output(response: &str) -> (i32, String) {
    let program = format!(
        "{}\nimport json\nsys.exit(output(json.loads({response:?}), False))\n",
        include_str!("../../remote_work/shim.py")
            .replace("if __name__ == \"__main__\":", "if False:")
    );
    let result = Command::new("python3")
        .args(["-I", "-c", &program])
        .output()
        .unwrap();
    (
        result.status.code().unwrap(),
        String::from_utf8(result.stdout).unwrap(),
    )
}

/// The full CLI exits 4 when there is nothing to show; so does the shim.
#[test]
fn an_empty_remote_note_listing_exits_4_like_the_full_cli() {
    let (status, text) =
        output(r#"{"status":"work","reply":{"kind":"notes","notes":[],"omitted":0}}"#);
    assert_eq!(status, 4);
    assert_eq!(text.trim(), "No worktree notes");
    let (status, _) =
        output(r#"{"status":"work","reply":{"kind":"notes","notes":[],"omitted":3}}"#);
    assert_eq!(status, 0);
    let (status, _) = output(r#"{"status":"work","reply":{"kind":"note","note":null}}"#);
    assert_eq!(status, 4);
}

#[test]
fn remote_tab_replies_format_tabs_and_close_finished_summaries() {
    let (status, text) = output(
        r#"{"status":"tab","reply":{"kind":"tabs","tabs":[{"id":4,"kind":"core_terminal","title":"Agent","location":"t2","workspace":"kept-1","host":"ssh:box","opened_by":null,"panes":[{"id":"t2","agent":"claude","agent_status":"done","lifecycle":"running"}],"close_finished":{"eligible":true}}]}}"#,
    );
    assert_eq!(status, 0);
    assert!(text.contains("4\tcore_terminal\tAgent\tt2"));
    assert!(text.contains("t2=done/running [claude]"));
    assert!(text.contains("close-finished: eligible"));

    let (status, text) = output(
        r#"{"status":"tab","reply":{"kind":"closed_finished","workspace":"kept-1","host":"ssh:box","closed":[{"id":4,"title":"Agent","panes":["t2"]}],"skipped":[{"id":3,"title":"Caller","reason":"caller_tab","detail":"caller's own tab is protected"}]}}"#,
    );
    assert_eq!(status, 0);
    assert!(text.contains("Closed 1 finished tab(s), skipped 1 tab(s)"));
    assert!(text.contains("closed\t4\tAgent\t[t2]"));
    assert!(text.contains("skipped\t3\tCaller\tcaller_tab"));
}

/// Runs the shim's `parse` on `args`, returning the request it would send or
/// the usage error it refuses with.
fn request(args: &[&str]) -> Result<String, String> {
    let args = serde_json::to_string(args).unwrap();
    let program = format!(
        "{}\nimport json\ntry:\n    print(parse(json.loads({args:?}))[0])\nexcept ValueError as error:\n    print('error: ' + str(error))\n",
        include_str!("../../remote_work/shim.py")
            .replace("if __name__ == \"__main__\":", "if False:")
    );
    let result = Command::new("python3")
        .args(["-I", "-c", &program])
        .output()
        .unwrap();
    let text = String::from_utf8(result.stdout).unwrap().trim().to_owned();
    match text.strip_prefix("error: ") {
        Some(error) => Err(error.to_owned()),
        None => Ok(text),
    }
}

/// What an SSH host's agent sends is what the app's own CLI sends.
#[test]
fn remote_progress_requests_decode_as_the_apps_own() {
    use crate::control::protocol::work::{Progress, ProgressState, WorkOp, remote};
    let set = |state, label: Option<&str>| WorkOp::SetProgress {
        progress: Some(Progress {
            state,
            label: label.map(str::to_owned),
        }),
    };
    for (args, expected) in [
        (&["progress"][..], WorkOp::ProgressStatus),
        (&["signing", "create"], WorkOp::SigningOpen {}),
        (&["signing", "open"], WorkOp::SigningOpen {}),
        (&["progress", "status"], WorkOp::ProgressStatus),
        (
            &["progress", "clear"],
            WorkOp::SetProgress { progress: None },
        ),
        (
            &["progress", "15%", "--label", "Running tests"],
            set(
                ProgressState::Running { percent: 15 },
                Some("Running tests"),
            ),
        ),
        (
            &["progress", "--label=Indexing", "busy"],
            set(ProgressState::Busy, Some("Indexing")),
        ),
        (&["progress", "done"], set(ProgressState::Done, None)),
        (
            &["progress", "failed", "42"],
            set(ProgressState::Failed { percent: Some(42) }, None),
        ),
        (
            &["progress", "failed"],
            set(ProgressState::Failed { percent: None }, None),
        ),
    ] {
        let text = request(args).unwrap();
        let decoded = remote::Request::decode(&text).unwrap();
        assert_eq!(decoded.operation, expected, "{args:?}");
    }
    for args in [
        &["progress", "101"][..],
        &["progress", "-5"],
        &["progress", "15.5"],
        &["progress", "paused"],
        &["progress", "15", "20"],
        &["progress", "clear", "--label", "x"],
        &["progress", "--label", "x"],
        &["progress", "15", "--label"],
    ] {
        assert!(request(args).is_err(), "{args:?}");
    }
}

#[test]
fn remote_progress_replies_read_as_the_full_clis() {
    let (status, text) = output(
        r#"{"status":"work","reply":{"kind":"progress","progress":{"host":"box","workspace":"herdr","progress":{"state":{"kind":"running","percent":15},"label":"Running tests"}}}}"#,
    );
    assert_eq!(status, 0);
    assert_eq!(text.trim(), "herdr: 15%, Running tests");
    let (status, text) = output(
        r#"{"status":"work","reply":{"kind":"progress","progress":{"host":"box","workspace":"herdr","progress":{"state":{"kind":"failed","percent":42}}}}}"#,
    );
    assert_eq!(status, 0);
    assert_eq!(text.trim(), "herdr: failed at 42%");
    let (status, text) = output(
        r#"{"status":"work","reply":{"kind":"progress","progress":{"host":"box","workspace":"herdr","progress":null}}}"#,
    );
    assert_eq!(status, 0);
    assert_eq!(text.trim(), "herdr shows no progress");
}

/// A worktree created from an SSH host's terminal asks what the app's own
/// CLI asks, `--yes` and `--backend` included.
#[test]
fn remote_worktree_creations_decode_as_the_apps_own() {
    use crate::control::protocol::work::{WorkOp, remote};
    use sheprd_backend::WorktreeBackend;
    let create = |branch: Option<&str>, backend, base: Option<&str>, yes| WorkOp::KeptCreate {
        host: None,
        agent: None,
        prompt: None,
        branch: branch.map(str::to_owned),
        backend,
        base: base.map(str::to_owned),
        cwd: None,
        yes,
    };
    for (args, expected) in [
        (&["worktree", "create"][..], create(None, None, None, false)),
        (
            &[
                "worktree",
                "create",
                "--agent=codex",
                "--prompt",
                "check tests",
                "--yes",
            ],
            WorkOp::KeptCreate {
                host: None,
                agent: Some("codex".into()),
                prompt: Some("check tests".into()),
                branch: None,
                backend: None,
                base: None,
                cwd: None,
                yes: true,
            },
        ),
        (
            &["worktree", "create", "feature", "--yes"],
            create(Some("feature"), None, None, true),
        ),
        (
            &["worktree", "create", "--backend", "tmux", "--yes", "fix"],
            create(Some("fix"), Some(WorktreeBackend::TMUX), None, true),
        ),
        (
            &["worktree", "create", "--backend=herdr-core", "--base=HEAD"],
            create(None, Some(WorktreeBackend::CORE), Some("HEAD"), false),
        ),
        (
            &["worktree", "create", "--backend", "t3code", "x"],
            create(Some("x"), Some(WorktreeBackend::T3), None, false),
        ),
    ] {
        let text = request(args).unwrap();
        let decoded = remote::Request::decode(&text).unwrap();
        assert_eq!(decoded.operation, expected, "{args:?}");
        let expected_wait = if !args.contains(&"--yes") {
            0
        } else if args.contains(&"--agent=codex") {
            600
        } else {
            120
        };
        assert_eq!(decoded.operation.wait_seconds(), expected_wait, "{args:?}");
        let program = format!(
            "{}\nprint(wait_seconds(json.loads({text:?})['operation']))",
            include_str!("../../remote_work/shim.py")
                .replace("if __name__ == \"__main__\":", "if False:")
        );
        let shim = Command::new("python3")
            .args(["-I", "-c", &program])
            .output()
            .unwrap();
        assert!(shim.status.success());
        assert_eq!(
            String::from_utf8(shim.stdout).unwrap().trim(),
            expected_wait.max(30).to_string()
        );
    }
    let text = request(&[
        "worktree",
        "create",
        "--yes",
        "--cwd=/src/other",
        "--base",
        "origin/main",
    ])
    .unwrap();
    assert_eq!(
        remote::Request::decode(&text).unwrap().operation,
        WorkOp::KeptCreate {
            host: None,
            agent: None,
            prompt: None,
            branch: None,
            backend: None,
            base: Some("origin/main".into()),
            cwd: Some("/src/other".into()),
            yes: true,
        }
    );
    for args in [
        &["worktree", "create", "--cwd"][..],
        &["worktree", "create", "--backend", "screen"],
        &["worktree", "create", "--backend"],
        &["worktree", "create", "--force"],
        &["worktree", "create", "a", "b"],
    ] {
        assert!(request(args).is_err(), "{args:?}");
    }
    // Another host is named only from a terminal on the desktop.
    let refused = request(&["worktree", "create", "x", "--yes", "--host", "studio"]).unwrap_err();
    assert!(refused.contains("--host works only"), "{refused}");
}

/// An SSH host's agent marks and unmarks its own space as a local one does.
#[test]
fn remote_space_renames_decode_as_the_apps_own() {
    use crate::control::protocol::work::{SpaceNaming, WorkOp, remote};
    for (args, naming) in [
        (
            &["space", "rename", "Fix login"][..],
            SpaceNaming::Label("Fix login".into()),
        ),
        (
            &["space", "rename", "--prefix", "auto: "],
            SpaceNaming::Prefix("auto: ".into()),
        ),
        (
            &["space", "rename", "--remove-prefix=auto: "],
            SpaceNaming::RemovePrefix("auto: ".into()),
        ),
    ] {
        let decoded = remote::Request::decode(&request(args).unwrap()).unwrap();
        assert_eq!(decoded.operation, WorkOp::SpaceRename { naming });
    }
    for args in [
        &["space", "rename"][..],
        &["space", "rename", " "],
        &["space", "rename", "a", "b"],
        &["space", "rename", "a", "--prefix", "b"],
        &["space", "rename", "--prefix"],
        &["space", "list"],
    ] {
        assert!(request(args).is_err(), "{args:?}");
    }
    let (status, text) = output(
        r#"{"status":"work","reply":{"kind":"space_renamed","space":{"workspace":"space-1","label":"auto: fix","previous":"fix"}}}"#,
    );
    assert_eq!((status, text.trim()), (0, "space-1\tauto: fix"));
}

/// What the shim sends for `arguments`, how long it waits, or its refusal.
fn sent_for(arguments: &str) -> (i32, String) {
    let program = format!(
        "{}\nimport json\ntry:\n    asked = json.loads(parse({arguments:?}.split())[0])['operation']\n    print(json.dumps(asked, sort_keys=True), wait_seconds(asked))\nexcept ValueError as error:\n    print(error)\n    sys.exit(2)\n",
        include_str!("../../remote_work/shim.py")
            .replace("if __name__ == \"__main__\":", "if False:")
    );
    let result = Command::new("python3")
        .args(["-I", "-c", &program])
        .output()
        .unwrap();
    (
        result.status.code().unwrap(),
        String::from_utf8(result.stdout).unwrap().trim().to_owned(),
    )
}

#[test]
fn remote_teleport_takes_the_forms_of_the_full_cli() {
    for (arguments, sent) in [
        (
            "teleport --to box",
            r#"{"host": "box", "op": "teleport"} 30"#,
        ),
        (
            "teleport --to auto --when-idle --yes",
            r#"{"op": "teleport_auto", "when_idle": true, "yes": true} 45"#,
        ),
        (
            "teleport --dry-run --to=box",
            r#"{"dry_run": true, "host": "box", "op": "teleport_auto"} 45"#,
        ),
        ("teleport --to auto", r#"{"op": "teleport_auto"} 45"#),
        ("teleport status", r#"{"op": "teleport_status"} 30"#),
        ("teleport cancel", r#"{"op": "teleport_cancel"} 30"#),
    ] {
        assert_eq!(sent_for(arguments), (0, sent.to_owned()), "{arguments}");
        // The app reads exactly that.
        let (operation, _) = sent.rsplit_once(' ').unwrap();
        serde_json::from_str::<crate::control::protocol::work::WorkOp>(operation).unwrap();
    }
    for refused in [
        "teleport",
        "teleport --yes",
        "teleport --to auto --when-idle",
        "teleport --to box --to farm",
        "teleport other --to auto --yes",
    ] {
        assert_eq!(sent_for(refused).0, 2, "{refused}");
    }
}

#[test]
fn remote_teleport_replies_read_as_in_the_full_cli() {
    use crate::control::protocol::{
        Response,
        work::{Reply, TeleportDecision, TeleportMove, TeleportState},
    };
    let printed = |reply| output(&serde_json::to_string(&Response::Work { reply }).unwrap());
    let (status, text) = printed(Reply::TeleportDecision {
        decision: TeleportDecision {
            from: "laptop".into(),
            to: Some("box".into()),
            reason: "it has room".into(),
        },
    });
    assert_eq!(status, 0);
    assert_eq!(text.trim(), "Would move from laptop to box: it has room");
    let (status, text) = printed(Reply::TeleportMove {
        moving: Some(TeleportMove {
            worktree: "feature".into(),
            from: "laptop".into(),
            to: None,
            state: TeleportState::Queued,
            detail: None,
            expires_in_seconds: Some(1799),
        }),
    });
    assert_eq!(status, 0);
    assert_eq!(
        text.trim(),
        "feature: queued to move from laptop to a less busy host (dropped in 30 min)"
    );
    let (status, _) = printed(Reply::TeleportMove { moving: None });
    assert_eq!(status, 4);
}

/// A relay to a chat that takes its time: it keeps what it was sent only if
/// its input is still open when it answers, as the chat drops a client that
/// left.
#[cfg(unix)]
const RELAY: &str = r#"#!/usr/bin/env python3
import json, os, select, sys
out = os.environ["OUT"]
open(out + ".args", "w").write(" ".join(sys.argv[1:]))
def frame():
    size = sys.stdin.buffer.read(4)
    return size + sys.stdin.buffer.read(int.from_bytes(size, "little"))
def answer(message):
    data = json.dumps(message).encode()
    sys.stdout.buffer.write(len(data).to_bytes(4, "little") + data)
    sys.stdout.buffer.flush()
sent = frame() + (command := frame())
answer({"type": "welcome"})
if select.select([sys.stdin], [], [], 0.3)[0]:
    sys.exit("left before the answer")
open(out, "wb").write(sent)
answer({"type": "ack", "id": json.loads(command[4:])["id"]})
sys.stdin.buffer.read()
"#;

/// The command the shim has the callers chat take for `response`.
#[cfg(unix)]
fn told(response: &str) -> sheprd_chat_protocol::Command {
    use sheprd_chat_protocol::{ClientMessage, read_frame};
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let relay = dir.path().join("sheprd-acp");
    std::fs::write(&relay, RELAY).unwrap();
    std::fs::set_permissions(&relay, std::fs::Permissions::from_mode(0o700)).unwrap();
    let program = format!(
        "{}\ntell_chat(json.loads({response:?}))\n",
        include_str!("../../remote_work/shim.py")
            .replace("if __name__ == \"__main__\":", "if False:")
    );
    let out = dir.path().join("sent");
    let chat = "0123456789abcdef0123456789abcdef";
    let status = Command::new("python3")
        .args(["-I", "-c", &program])
        .env("PATH", format!("{}:/usr/bin:/bin", dir.path().display()))
        .env("SHEPRD_CHAT_ENDPOINT", chat)
        .env("OUT", &out)
        .status()
        .unwrap();
    assert!(status.success());
    let args = std::fs::read_to_string(dir.path().join("sent.args")).unwrap();
    assert_eq!(args.trim(), format!("connect {chat}"));

    let sent = std::fs::read(&out).unwrap();
    let mut sent = sent.as_slice();
    let hello = read_frame::<_, ClientMessage>(&mut sent).unwrap();
    assert!(matches!(hello, Some(ClientMessage::Hello { .. })));
    let Some(ClientMessage::Command { command, .. }) = read_frame(&mut sent).unwrap() else {
        panic!("a command");
    };
    command
}

/// The chat an agent runs in hears of the worktrees it made and the tabs it
/// closed, over the program that relays to its socket.
#[cfg(unix)]
#[test]
fn a_created_worktree_and_closed_tabs_are_named_to_the_callers_chat() {
    use sheprd_chat_protocol::{AgentClosed, Command as Sent, StartedWorktree};
    let worktree = StartedWorktree {
        branch: Some("fix".to_owned()),
        path: "/w/fix".into(),
        space: Some("w".to_owned()),
    };
    assert_eq!(
        told(
            r#"{"status":"work","reply":{"kind":"worktrees","worktrees":[{"host":"box","workspace":"w","path":"/w/fix","branch":"fix","linked":true}]}}"#
        ),
        Sent::WatchWorktree { worktree }
    );
    let closed = AgentClosed {
        folders: Vec::new(),
        panes: vec!["t2".to_owned()],
    };
    assert_eq!(
        told(
            r#"{"status":"tab","reply":{"kind":"closed_finished","workspace":"w","host":"box","dry_run":false,"closed":[{"id":4,"title":"Done","panes":["t2"]}],"skipped":[]}}"#
        ),
        Sent::AgentClosed { closed }
    );
}
