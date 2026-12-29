//! Linters and type checkers, alone and in one call with tests.

use super::*;

fn proof(command: &str, output: &str) -> Proof {
    Proof::of(&transcript(vec![
        edit("a.ts"),
        printed(command, OK, output),
    ]))
}

#[test]
fn oxlint_and_tsrs_are_checks() {
    for (command, check) in [
        ("./node_modules/.bin/oxlint --type-aware src", Check::Lint),
        ("npx oxlint", Check::Lint),
        (
            "tsrs --noEmit --incremental --tsBuildInfoFile /tmp/a.info",
            Check::Build,
        ),
    ] {
        let proof = proof(command, "");
        assert_eq!(proof.checks, [(check, Outcome::Passed)], "{command}");
        assert!(kept_after(command), "{command}");
    }
}

#[test]
fn a_linter_that_rewrites_or_only_prints_is_no_check() {
    for command in [
        "oxlint --fix",
        "oxlint --fix-suggestions src",
        "oxlint --fix-dangerously src",
        "npx oxlint '--fix' src",
        "oxlint --init",
        "oxlint --rules",
        "oxlint --print-config",
        "oxlint --debug=files src",
        "oxlint -V",
        "tsrs --init",
        "tsrs -v",
        "tsrs --showconfig",
        "tsc --listFilesOnly",
        "tsc --build --clean",
    ] {
        assert!(proof(command, "").checks.is_empty(), "{command}");
        assert!(!kept_after(command), "{command}");
    }
}

#[test]
fn tests_beside_other_checks_end_as_they_say() {
    let vitest = "/x/sheprd chat rail run --name T -- ./node_modules/.bin/vitest run a 2>&1 | tail";
    let passed = "      Tests  214 passed (214)";
    // What oxlint says is its own exit status, which nothing hides.
    let shown = format!("{vitest}; oxlint a.ts");
    assert_eq!(proof(&shown, passed).verdict(), Verdict::Proven);
    assert_eq!(
        proof(&shown, "Tests  1 failed | 213 passed (214)").verdict(),
        Verdict::Failed
    );
    assert_eq!(proof(&shown, "").verdict(), Verdict::Unproven);
    // This may be of either, so it is laid on neither.
    assert_eq!(
        proof(&shown, &format!("error: no such file\n{passed}")).verdict(),
        Verdict::Unproven
    );
    // Whose count it is cannot be told.
    for other in ["cargo test | tail", "just ci | tail", "npm run lint"] {
        let command = format!("{vitest}; {other}");
        assert_eq!(
            proof(&command, passed).verdict(),
            Verdict::Unproven,
            "{other}"
        );
    }
}

/// The tests passed, but nobody saw how the linter and type checker ended.
#[test]
fn checks_a_pipe_hid_are_named_rather_than_called_edits() {
    let worker = "/x/sheprd chat rail run --name T -- ./node_modules/.bin/vitest run a 2>&1 | tail -12
./node_modules/.bin/oxlint a.ts | tail -5
B=$(mktemp); ./node_modules/.bin/tsrs --noEmit --incremental --tsBuildInfoFile $B.info 2>&1 | grep \"connection-\"; rm -f $B $B.info";
    let mut tool = script(worker, OK);
    tool.content.push(ToolContent::Text {
        text: "      Tests  214 passed (214)".into(),
    });
    let proof = Proof::of(&transcript(vec![edit("a.ts"), tool]));
    assert_eq!(
        proof.checks,
        [
            (Check::Build, Outcome::Unknown),
            (Check::Lint, Outcome::Unknown),
            (Check::Tests, Outcome::Passed),
        ]
    );
    assert_eq!(proof.verdict(), Verdict::Unproven);
}
