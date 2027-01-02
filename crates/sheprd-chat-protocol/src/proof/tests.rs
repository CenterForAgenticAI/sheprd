use super::*;
use crate::{Entry, EntryId};

mod tools;
mod variables;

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
fn user_commands_are_not_reported_as_worker_checks() {
    let personal = |command| Tool {
        kind: ToolKind::UserCommand,
        ..run(command, OK)
    };
    assert_eq!(
        verdict(vec![edit("a.rs"), personal("cargo test")]),
        Verdict::Unproven
    );
    assert_eq!(
        verdict(vec![
            edit("a.rs"),
            run("cargo test", OK),
            personal("cargo fmt")
        ]),
        Verdict::Stale
    );
}

#[test]
fn agent_call_ids_cannot_hide_a_failed_check() {
    let ambiguous = |status| Tool {
        call_id: "sheprd-run-d8fa219b-b617-4dd8-813e-960b2d7ff158".into(),
        ..run("cargo test", status)
    };
    assert_eq!(
        verdict(vec![edit("a.rs"), ambiguous(OK)]),
        Verdict::Unproven
    );
    let failed = ambiguous(FAILED);
    assert_eq!(
        verdict(vec![edit("a.rs"), run("cargo test", OK), failed]),
        Verdict::Failed
    );
}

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
        command::steps(command, false)
            .into_iter()
            .filter_map(|step| match step {
                Step::Check(found) => Some(found.check),
                Step::Edit | Step::Hidden | Step::HiddenOrEdit | Step::Move(_) | Step::Unknown => {
                    None
                }
            })
            .collect::<Vec<_>>()
    };
    for (command, check) in [
        ("RUST_LOG=debug cargo +nightly nextest run", Check::Tests),
        ("pnpm run test:unit", Check::Tests),
        ("just format-check", Check::Checks),
        ("npx tsc --noEmit", Check::Build),
        ("python3 -m pytest tests", Check::Tests),
        ("python3 -m unittest -v", Check::Tests),
        ("rustfmt --check src/lib.rs", Check::Lint),
        ("./gradlew --offline :app:testDebugUnitTest", Check::Tests),
        ("gradle -p clients/kotlin test jar", Check::Tests),
        ("./gradlew :app:connectedPlayDebugAndroidTest", Check::Tests),
        ("./gradlew testClasses", Check::Build),
        ("./gradlew -x test build", Check::Build),
        ("./gradlew :app:lintPlayDebug", Check::Lint),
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
        "rustfmt src/lib.rs",
        "echo 'cargo test; just ci'",
        "git commit -m test",
        "./gradlew --dry-run :app:testDebugUnitTest",
        "./gradlew test -m",
        "./gradlew test --test-dry-run",
        "./gradlew buildEnvironment",
        "./gradlew testFixturesJar",
        "./gradlew lintFix",
        "./gradlew test spotlessApply",
        "./gradlew -x test",
    ] {
        assert!(found(command).is_empty(), "{command}");
    }
}

/// Whether tests that passed still count after `command` ran.
fn kept_after(command: &str) -> bool {
    let tools = vec![edit("a.rs"), run("cargo test", OK), run(command, OK)];
    match verdict(tools) {
        Verdict::Proven => true,
        Verdict::Stale => false,
        other => panic!("{command}: {other:?}"),
    }
}

#[test]
fn a_command_that_may_change_code_makes_an_earlier_check_stale() {
    for command in [
        "sed -i '' 's/a/b/' src/a.rs",
        "sed -Ei.bak s/a/b/ src/a.rs",
        "perl -pi -e 's/a/b/' src/a.rs",
        "git apply fix.patch",
        "git checkout main -- src",
        "git -C . merge origin/main",
        "git stash pop",
        "cargo fmt",
        "cargo clippy --fix",
        "npx eslint --fix .",
        "just format",
        "npm run lint:fix",
        "echo 'fn a() {}' > src/a.rs",
        "echo b >>src/a.rs",
        "cat x | tee src/a.rs",
        "echo \"$(sed -i s/a/b/ a.rs)\"",
        "(cd src && git apply x)",
        "echo `./generate`",
        "find . -name '*.rs' -exec rm {} +",
        "python3 scripts/rewrite.py",
        "true && ./generate",
        "sleep 1 & ./generate",
        "if true; then ./generate; fi",
        "git status > /tmp/../src/a.rs",
    ] {
        assert!(!kept_after(command), "{command}");
    }
}

#[test]
fn a_command_known_to_change_nothing_keeps_a_check() {
    for command in [
        "git status && git diff | head -20",
        "git add -A && git commit -m 'fix: a > b; rm it'",
        "git -c user.name=a push origin HEAD 2>&1 | tail -3",
        "gh pr create --title a --body-file /tmp/body.md",
        "rg -n 'sed -i' src 2>/dev/null",
        "sed -n '1,5p' src/a.rs",
        "cat src/a.rs > /tmp/a.rs",
        "echo done &> $TMPDIR/x",
        "ls # ; ./generate",
        "cargo clippy --help",
    ] {
        assert!(kept_after(command), "{command}");
    }
}

/// A call as a bridge shows one of several lines: its title quotes the first
/// and its content starts with them all.
fn script(text: &str, status: ToolStatus) -> Tool {
    let mut lines = text.lines();
    let first = lines.next().unwrap_or_default();
    let more = lines.count();
    Tool {
        title: format!("`{first}` (+{more} more lines)"),
        ..printed(first, status, text)
    }
}

#[test]
fn a_script_is_read_whole() {
    let after = |text| verdict(vec![edit("a.rs"), run("cargo test", OK), script(text, OK)]);
    let commit = "git commit -m \"$(cat <<'EOF'\nfix: it's \"done\"\n\nRun `x`; sed -i y\nEOF\n)\"\ngit push";
    assert_eq!(after(commit), Verdict::Proven);
    assert_eq!(
        after("git commit -F - <<EOF\nfix: a\nEOF\nsed -i s/a/b/ a.rs"),
        Verdict::Stale
    );
    assert_eq!(after("cat <<EOF\n$(./generate)\nEOF"), Verdict::Stale);
    // Without its text, there is no saying what the rest does.
    let unseen = run("ls", OK);
    let unseen = Tool {
        title: "`ls` (+2 more lines)".into(),
        ..unseen
    };
    assert_eq!(
        verdict(vec![edit("a.rs"), run("cargo test", OK), unseen]),
        Verdict::Stale
    );
    // The last line's status is the script's.
    let last = script("cd app\ncargo test", OK);
    assert_eq!(verdict(vec![edit("a.rs"), last]), Verdict::Proven);
    let hidden = script("cargo test\necho 5 passed", OK);
    assert_eq!(verdict(vec![edit("a.rs"), hidden]), Verdict::Unproven);
}

#[test]
fn an_edit_in_a_command_counts_in_its_order() {
    assert_eq!(
        verdict(vec![run("sed -i s/a/b/ a.rs && cargo test", OK)]),
        Verdict::Proven
    );
    assert_eq!(
        verdict(vec![run("cargo test && sed -i s/a/b/ a.rs", OK)]),
        Verdict::Stale
    );
}

#[test]
fn a_check_that_may_not_have_run_proves_nothing() {
    for command in [
        "git diff --quiet || cargo test",
        "true || cargo test",
        "cargo test &",
        "cargo test & true",
        "echo pipefail; cargo test | tail",
        "cargo test | tail; set -o pipefail",
        "cargo test --help",
        "cargo test -- --list",
        "cargo build '--help'",
        "cargo nextest list",
        "just -n test",
        "pytest --collect-only",
        "echo ok # && cargo test",
    ] {
        assert_eq!(
            verdict(vec![edit("a.rs"), run(command, OK)]),
            Verdict::Unproven,
            "{command}"
        );
    }
    let proof = Proof::of(&transcript(vec![
        edit("a.rs"),
        run("cargo test --no-run", OK),
    ]));
    assert_eq!(proof.checks, [(Check::Build, Outcome::Passed)]);
    let strict = run("set -euo pipefail; cargo test 2>&1 | tail", OK);
    assert_eq!(verdict(vec![edit("a.rs"), strict]), Verdict::Proven);
}

#[test]
fn a_failure_stands_until_the_same_command_passes() {
    let failed = |then: Vec<Tool>| {
        let mut tools = vec![edit("a.rs"), run("cargo test -p a", FAILED)];
        tools.extend(then);
        verdict(tools)
    };
    assert_eq!(failed(vec![run("cargo test -p b", OK)]), Verdict::Failed);
    assert_eq!(
        failed(vec![run("cd other && cargo test -p a", OK)]),
        Verdict::Failed
    );
    assert_eq!(
        failed(vec![run("cargo test -p b", OK), run("cargo test -p a", OK)]),
        Verdict::Proven
    );
    // One of these failed, and a pass elsewhere does not say which.
    assert_eq!(
        verdict(vec![
            edit("a.rs"),
            run("cargo test -p a && cargo clippy", FAILED),
            run("cargo test -p b", OK),
            run("cargo clippy", OK),
        ]),
        Verdict::Unproven
    );
}

#[test]
fn a_failure_printed_early_is_not_missed() {
    let mut tool = printed("cargo test | tail", OK, "test result: FAILED. 2 failed");
    tool.content.push(ToolContent::Text {
        text: "test result: ok. 9 passed".into(),
    });
    assert_eq!(verdict(vec![edit("a.rs"), tool]), Verdict::Failed);
}

#[test]
fn a_failure_stands_until_its_own_folder_passes() {
    let after = |calls: &[(&str, ToolStatus)]| {
        let mut tools = vec![edit("a.rs")];
        tools.extend(calls.iter().map(|(command, status)| run(command, *status)));
        verdict(tools)
    };
    // The shell may be where an earlier call left it.
    for between in [
        "cd ../b",
        "cd ../b && ls",
        "cd /work/b",
        "cd \"$OTHER\"",
        "cd -",
        "pushd ../b",
        "ls || cd ../b",
        "if ls; then cd ../b; fi",
        "command cd ../b",
    ] {
        assert_eq!(
            after(&[
                ("cd a", OK),
                ("cargo test", FAILED),
                (between, OK),
                ("cargo test", OK),
            ]),
            Verdict::Failed,
            "{between}"
        );
    }
    assert_eq!(
        after(&[
            ("cd x && cd a && cargo test", FAILED),
            ("cd y && cd a && cargo test", OK),
        ]),
        Verdict::Failed
    );
    for (first, then) in [
        ("cargo test", "cargo test"),
        ("cd /work/a && cargo test", "cd /work/a && cargo test"),
        ("cd /work/a; cargo test", "cd /work/b/../a && cargo test"),
    ] {
        assert_eq!(
            after(&[(first, FAILED), ("git status", OK), (then, OK)]),
            Verdict::Proven,
            "{first}"
        );
    }
    // A shell kept between them is in `a/a` by the second.
    assert_eq!(
        after(&[("cd a && cargo test", FAILED), ("cd a && cargo test", OK),]),
        Verdict::Failed
    );
    for search in ["rg cd src", "grep -rn pushd .", "echo cd web"] {
        assert_eq!(
            after(&[("cargo test", FAILED), (search, OK), ("cargo test", OK)]),
            Verdict::Proven,
            "{search}"
        );
    }
    // There and back.
    assert_eq!(
        after(&[
            ("cargo test", FAILED),
            ("cd web", OK),
            ("ls", OK),
            ("cd ..", OK),
            ("cargo test", OK),
        ]),
        Verdict::Proven
    );
}

#[test]
fn a_sub_agents_shell_moves_on_its_own() {
    let moved = Tool {
        parent: Some("task".into()),
        ..run("cd web", OK)
    };
    assert_eq!(
        verdict(vec![
            edit("a.rs"),
            run("cargo test", FAILED),
            moved,
            run("cargo test", OK),
        ]),
        Verdict::Proven
    );
}

#[test]
fn saving_a_checks_output_does_not_make_it_stale() {
    for command in [
        "cargo test --message-format=json > results.json",
        "cargo test > results.json 2>&1",
        "just test &> out.json",
    ] {
        assert_eq!(
            verdict(vec![edit("a.rs"), run(command, OK)]),
            Verdict::Proven,
            "{command}"
        );
    }
    // What it printed is in the code now, unchecked.
    for command in [
        "cargo test && echo x > a.rs",
        "cargo test >> src/lib.rs",
        "cargo test > src/lib.rs",
        "cargo test 2>> src/lib.rs",
        "cargo test &>> src/lib.rs",
        "cargo test > package.json",
        "cargo test >> results.json",
    ] {
        assert_eq!(
            verdict(vec![edit("a.rs"), run(command, OK)]),
            Verdict::Stale,
            "{command}"
        );
    }
}

#[test]
fn a_command_codex_wraps_in_a_shell_is_read_through() {
    let after = |command: &str, status| verdict(vec![edit("a.rs"), run(command, status)]);
    assert_eq!(after("/bin/zsh -lc 'cargo test -p a'", OK), Verdict::Proven);
    assert_eq!(after("bash -lc \"cargo test 'a b'\"", OK), Verdict::Proven);
    assert_eq!(after("/bin/zsh -lc 'cargo test'", FAILED), Verdict::Failed);
    // Quoted the way Codex joins a script with quotes of both kinds.
    assert_eq!(
        after(r#"/bin/zsh -lc 'cargo test '"'"'a b'"'"''"#, OK),
        Verdict::Proven
    );
    let kept = |command| kept_after(&format!("/bin/zsh -lc '{command}'"));
    assert!(kept("git status --short && rg foo src"));
    assert!(!kept("sed -i s/a/b/ src/a.rs"));
    assert!(!kept("python3 fix.py"));
}

#[test]
fn a_shell_command_not_read_for_sure_proves_nothing() {
    for command in [
        "/bin/zsh -lc 'cargo test | tail -3'",
        "/bin/zsh -lc 'cargo test; true'",
        "/bin/zsh -lc 'cargo test' extra",
        "/bin/zsh -lc \"$SCRIPT\"",
        "/bin/zsh script.sh",
        "/bin/zsh -lc 'cargo test",
    ] {
        assert_ne!(
            verdict(vec![edit("a.rs"), run(command, OK)]),
            Verdict::Proven,
            "{command}"
        );
    }
}

#[test]
fn a_background_tasks_own_row_is_not_a_command() {
    let row = Tool {
        call_id: format!("{}4:abcd:1", crate::BACKGROUND_ROW),
        ..tool(ToolKind::Execute, "Task: Watch the checks", OK)
    };
    let tools = vec![edit("a.rs"), run("cargo test", OK), row];
    assert_eq!(verdict(tools), Verdict::Proven);
}

#[test]
fn a_time_limit_is_looked_through() {
    let tools = |command| vec![edit("a.rs"), run(command, OK)];
    assert_eq!(verdict(tools("timeout 300 cargo test")), Verdict::Proven);
    assert_eq!(verdict(tools("timeout -v 5m cargo test")), Verdict::Proven);
    assert!(kept_after("timeout 30 git fetch"));
    assert!(!kept_after("timeout 30 ./fix.sh"));
    assert!(!kept_after("timeout -s KILL 30 ./fix.sh"));
}

#[test]
fn a_quoted_word_is_one_word() {
    assert!(kept_after(
        "git -c credential.helper= -c credential.helper='!gh auth git-credential' push origin HEAD"
    ));
    assert!(kept_after(r#"git -C "/tmp/a folder" status"#));
    assert!(!kept_after("git -C '/tmp/a folder' checkout main"));
    // What only a quoted word says is no flag of the check.
    let tools = vec![edit("a.rs"), run("pytest -k 'not --help or slow'", OK)];
    assert_eq!(verdict(tools), Verdict::Proven);
}

#[test]
fn legacy_command_directory_changes_keep_failures_in_other_folders() {
    let change_folder = Tool {
        call_id: "sheprd-run-d8fa219b-b617-4dd8-813e-960b2d7ff158".into(),
        ..run("cd /work/b", OK)
    };
    let after = |cd| {
        verdict(vec![
            edit("a.rs"),
            run("cargo test", FAILED),
            cd,
            run("cargo test", OK),
        ])
    };
    assert_eq!(after(change_folder.clone()), Verdict::Failed);
    assert_eq!(
        after(Tool {
            kind: ToolKind::UserCommand,
            ..change_folder
        }),
        Verdict::Proven
    );
}

#[test]
fn overlapping_personal_edits_require_a_fresh_check_after_completion() -> crate::Result<()> {
    use crate::Change;
    let personal = |status| Tool {
        kind: ToolKind::UserCommand,
        ..run("cargo fmt", status)
    };
    let mut chat = transcript(vec![
        edit("a.rs"),
        personal(ToolStatus::InProgress),
        run("cargo test", OK),
    ]);
    assert_eq!(Proof::of(&chat).verdict(), Verdict::Stale);
    chat.apply(&Change::Replace {
        entry: Entry {
            id: EntryId(2),
            kind: EntryKind::Tool(personal(OK)),
        },
    })?;
    assert_eq!(Proof::of(&chat).verdict(), Verdict::Stale);
    let mut snapshot = transcript(vec![edit("a.rs"), personal(OK), run("cargo test", OK)]);
    snapshot.apply_meta(chat.meta());
    assert_eq!(Proof::of(&snapshot).verdict(), Verdict::Stale);
    chat.apply(&Change::Push {
        entry: Entry {
            id: EntryId(4),
            kind: EntryKind::Tool(run("cargo test", OK)),
        },
    })?;
    assert_eq!(Proof::of(&chat).verdict(), Verdict::Proven);
    Ok(())
}

#[test]
fn clipping_finished_personal_commands_preserves_fresh_checks() -> crate::Result<()> {
    use crate::Change;
    for status in [OK, FAILED] {
        let personal = |output: &str| Tool {
            kind: ToolKind::UserCommand,
            ..printed("cargo fmt", status, output)
        };
        let mut chat = transcript(vec![
            edit("a.rs"),
            personal(&"x".repeat(8192)),
            run("cargo test", OK),
        ]);
        chat.checks_stale_through = Some(EntryId(2));
        assert_eq!(Proof::of(&chat).verdict(), Verdict::Proven);
        chat.apply(&Change::Replace {
            entry: Entry {
                id: EntryId(2),
                kind: EntryKind::Tool(personal("x… (truncated)")),
            },
        })?;
        assert_eq!(chat.checks_stale_through, Some(EntryId(2)));
        assert_eq!(Proof::of(&chat).verdict(), Verdict::Proven);
    }
    Ok(())
}
