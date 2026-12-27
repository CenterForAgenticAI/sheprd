use super::*;
use sheprd_chat_protocol::{Entry, EntryId};

fn transcript(tools: Vec<Tool>) -> Transcript {
    Transcript {
        entries: tools
            .into_iter()
            .zip(1..)
            .map(|(tool, id)| Entry {
                id: EntryId(id),
                kind: EntryKind::Tool(tool),
            })
            .collect(),
        ..Transcript::default()
    }
}

fn tool(kind: ToolKind, title: &str, status: ToolStatus) -> Tool {
    Tool {
        call_id: title.into(),
        content: Vec::new(),
        kind,
        locations: Vec::new(),
        parent: None,
        started_ms: None,
        status,
        title: title.into(),
    }
}

fn edit(path: &str) -> Tool {
    Tool {
        locations: vec![path.into()],
        ..tool(ToolKind::Edit, "Edit", ToolStatus::Completed)
    }
}

fn run(command: &str, status: ToolStatus) -> Tool {
    tool(ToolKind::Execute, &format!("`{command}`"), status)
}

fn printed(command: &str, status: ToolStatus, output: &str) -> Tool {
    Tool {
        content: vec![ToolContent::Text {
            text: output.into(),
        }],
        ..run(command, status)
    }
}

fn verdict(tools: Vec<Tool>) -> Verdict {
    Proof::of(&transcript(tools)).verdict()
}

const OK: ToolStatus = ToolStatus::Completed;
const FAILED: ToolStatus = ToolStatus::Failed;

#[test]
fn checks_after_the_last_edit_prove_it() {
    let proof = Proof::of(&transcript(vec![
        edit("src/a.rs"),
        run("cargo test -p a", OK),
        run("cargo clippy", OK),
    ]));
    assert_eq!(proof.verdict(), Verdict::Proven);
    assert!(proof.checks.contains(&(Check::Tests, Outcome::Passed)));
    assert!(proof.checks.contains(&(Check::Lint, Outcome::Passed)));
}

#[test]
fn an_edit_makes_an_earlier_check_stale_but_prose_does_not() {
    let after = |path| verdict(vec![edit("a.rs"), run("cargo test", OK), edit(path)]);
    assert_eq!(after("src/a.rs"), Verdict::Stale);
    assert_eq!(after("docs/guide.md"), Verdict::Proven);
    assert_eq!(after("CHANGELOG"), Verdict::Proven);
}

#[test]
fn the_newest_run_counts() {
    let runs = |first, second| {
        verdict(vec![
            edit("a.rs"),
            run("cargo test", first),
            run("cargo test", second),
        ])
    };
    assert_eq!(runs(FAILED, OK), Verdict::Proven);
    assert_eq!(runs(OK, FAILED), Verdict::Failed);
}

#[test]
fn work_without_a_check_is_unproven_and_none_needs_none() {
    assert_eq!(verdict(vec![edit("a.rs")]), Verdict::Unproven);
    assert_eq!(verdict(vec![run("git status", OK)]), Verdict::NoEdits);
}

#[test]
fn a_pipe_hides_the_status_unless_the_output_tells() {
    let piped = |output| {
        verdict(vec![
            edit("a.rs"),
            printed("cargo test 2>&1 | tail -5", OK, output),
        ])
    };
    assert_eq!(piped("compiling"), Verdict::Unproven);
    assert_eq!(
        piped("test result: ok. 12 passed; 0 failed"),
        Verdict::Proven
    );
    assert_eq!(
        piped("test result: ok. 3 passed; 0 failed\ntest result: FAILED. 1 passed; 2 failed"),
        Verdict::Failed
    );
    let kept = run("set -o pipefail; cargo test | tail", OK);
    assert_eq!(verdict(vec![edit("a.rs"), kept]), Verdict::Proven);
}

#[test]
fn what_follows_a_check_may_fail_in_its_place() {
    let line = "cargo test && git push";
    assert_eq!(
        verdict(vec![edit("a.rs"), run(line, FAILED)]),
        Verdict::Unproven
    );
    assert_eq!(verdict(vec![edit("a.rs"), run(line, OK)]), Verdict::Proven);
    let forgiven = run("cargo test || true", OK);
    assert_eq!(verdict(vec![edit("a.rs"), forgiven]), Verdict::Unproven);
}

#[test]
fn a_check_left_in_the_background_proves_nothing() {
    let started = printed(
        "just test",
        OK,
        "Command running in background with ID: b3x9k2.",
    );
    assert_eq!(verdict(vec![edit("a.rs"), started]), Verdict::Unproven);
}

#[test]
fn commands_name_what_they_check() {
    let found = |command: &str| {
        command::checks(&format!("`{command}`"))
            .into_iter()
            .map(|found| found.check)
            .collect::<Vec<_>>()
    };
    for (command, check) in [
        ("RUST_LOG=debug cargo +nightly nextest run", Check::Tests),
        ("pnpm run test:unit", Check::Tests),
        ("just format-check", Check::Checks),
        ("npx tsc --noEmit", Check::Build),
        ("python3 -m pytest tests", Check::Tests),
        (
            "/Applications/Sheprd.app/Contents/MacOS/sheprd chat rail run --name T -- just lint",
            Check::Lint,
        ),
    ] {
        assert_eq!(found(command), [check], "{command}");
    }
    assert_eq!(
        found("cd app && cargo fmt --check && cargo test"),
        [Check::Lint, Check::Tests]
    );
    for command in [
        "cargo fmt",
        "echo 'cargo test; just ci'",
        "git commit -m test",
    ] {
        assert!(found(command).is_empty(), "{command}");
    }
}
