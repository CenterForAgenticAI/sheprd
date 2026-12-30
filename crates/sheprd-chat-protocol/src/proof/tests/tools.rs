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
        // Without `-b`, this is `--declaration`.
        ("tsrs -d --outDir /tmp/a", Check::Build),
        // With it, `-v` is `--verbose`.
        ("tsc -b -v", Check::Build),
        ("tsc --build app -V", Check::Build),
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
        "tsc -b --dry",
        "tsrs --build --Dry",
        "tsrs -b -d",
        "tsc -b -v -d",
        "tsc -b -v --clean",
        "tsc -v -b",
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

/// The count may be of the run the others hide, and the one seen may have
/// printed nothing.
#[test]
fn a_count_is_of_no_run_when_another_command_hides_one() {
    let passed = "      Tests  214 passed (214)";
    for hides in [
        "(cd a && cargo test 2>&1 | tail -3)",
        "for p in a b; do cargo test -p $p | tail -3; done",
        "if cargo test | tail -3; then echo a; fi",
        "X=$(cargo test 2>&1 | tail -3); echo \"$X\"",
        "ls | xargs cargo test | tail -3",
    ] {
        for then in ["", "; oxlint src"] {
            let command = format!("{hides}; vitest run 2>&1 | tail -3{then}");
            assert_eq!(
                proof(&command, passed).verdict(),
                Verdict::Unproven,
                "{command}"
            );
        }
        // Its own exit status still says how it ended.
        let command = format!("{hides}; vitest run");
        assert_eq!(proof(&command, "").verdict(), Verdict::Proven, "{command}");
        let failed = verdict(vec![edit("a.ts"), run(&command, FAILED)]);
        assert_eq!(failed, Verdict::Failed, "{command}");
    }
    // This one never prints a count.
    let command = "if oxlint a.ts; then echo a; fi; vitest run | tail -3";
    assert_eq!(proof(command, passed).verdict(), Verdict::Proven);
}

#[test]
fn a_linter_that_cannot_start_is_no_failed_test() {
    let command = "vitest run | tail; oxlint src | tail";
    let broke = "Failed to parse oxlint configuration file.";
    let output = format!("Tests  214 passed (214)\n{broke}");
    assert_eq!(proof(command, &output).verdict(), Verdict::Unproven);
    // Alone, it can only be of the check itself.
    assert_eq!(proof("oxlint src | tail", broke).verdict(), Verdict::Failed);
    assert_eq!(
        proof(
            "pytest | tail; oxlint src",
            "FAILED tests/a.py::b\n3 passed"
        )
        .verdict(),
        Verdict::Failed
    );
}

#[test]
fn a_tasks_argument_is_no_task() {
    for command in [
        "just commit \"check\"",
        "just commit 'a:lint:b'",
        "npm run commit -- -m \"test\"",
        "npm run commit -- test",
    ] {
        assert!(proof(command, "").checks.is_empty(), "{command}");
        assert!(!kept_after(command), "{command}");
    }
    for command in [
        "just \"test\"",
        "npm run \"test:unit\" -- a",
        "pnpm --filter \"app\" test",
        "T=test; npm run \"$T\"",
        "T=test; cargo \"$T\"",
        "go 'test' ./...",
    ] {
        assert_eq!(
            proof(command, "").checks,
            [(Check::Tests, Outcome::Passed)],
            "{command}"
        );
    }
    // Quoted or not, it is the same check.
    let tools = vec![
        edit("a.ts"),
        run("vitest run \"a.test.ts\"", FAILED),
        run("vitest run a.test.ts", OK),
    ];
    assert_eq!(verdict(tools), Verdict::Proven);
}

#[test]
fn a_task_is_told_from_the_values_and_arguments_around_it() {
    for command in [
        "T=test; pnpm --filter app run \"$T\"",
        "pnpm -F app \"test\"",
        "pnpm -C app -w \"test\"",
        "npm -w app run \"test\"",
        "npm --prefix app run -- test",
        "yarn workspace app run \"test\"",
        "yarn --cwd app \"test\" -- a",
        "bun --cwd app run \"test\"",
        "make -- test",
        "make -C app \"test\"",
        "make -j 4 \"test\"",
        "make -j test",
        // Each is a target of its own.
        "make all \"test\"",
        "make -ks -j4 -Capp test",
        "make test -o a.o --old-file b.o",
        "just -qf app/justfile test",
        "just ios::test",
        "just test show -f a",
        "pnpm -r --stream test",
        "pnpm turbo run test",
        "pnpm exec playwright test",
        "npm exec -- turbo run test",
        "yarn nx test app",
        "yarn workspaces foreach -A run test",
        "npm --silent test",
        "just -- test",
        "npm test --no-update-notifier",
        "just -f app/justfile \"test\"",
        "just --set mode fast \"test\"",
    ] {
        let checks = proof(command, "").checks;
        assert_eq!(checks, [(Check::Tests, Outcome::Passed)], "{command}");
    }
    for command in [
        // Where it runs, not what.
        "pnpm --filter web-tests install",
        "npm --prefix tests install",
        "npm -w tests install",
        "yarn workspace tests install",
        "make -C tests clean",
        "make -f test.mk clean",
        "just -d tests deploy",
        "just --set mode test deploy",
        // What the task is given.
        "npm run commit -- test",
        "pnpm --filter app run commit \"test\"",
        "just commit \"test\"",
        "just show -f test",
        "just show test",
        "just show -- test",
        "pnpm exec echo test",
        "pnpm exec test -f package.json",
        "pnpm exec -- test -f package.json",
        "npm exec -- test -f package.json",
        "yarn workspaces foreach -A exec test -f package.json",
        "pnpm exec run test",
        "pnpm turbo run commit -- test",
        "make -C app \"clean\" \"-n\" test",
        "make NAME=a-test deploy",
        // The value of a flag.
        "make clean -o \"test\"",
        "make clean -W test",
        "make clean --old-file test",
        "make -kC test clean",
        "npm --loglevel test run deploy",
        // These run nothing.
        "make -t test",
        "make -kn test",
        "make -q test",
        "make --just-print test",
        "just --show test",
        "just --evaluate test",
        "npm ci",
        "pnpm add -D test-utils",
        // Nobody here knows what this does.
        "make --unheard-of test",
        "npm --unheard-of test run deploy",
        // A script takes the rest as its own.
        "npm run commit test",
        "just name=a-test deploy",
        // Whatever the script is called.
        "npm run 123 -- test",
        "npm run 123 \"test\"",
        "npm run run -- test",
    ] {
        assert!(proof(command, "").checks.is_empty(), "{command}");
    }
    // One that rewrites is no check wherever it stands.
    assert!(!kept_after("make -- test fix"));
    assert!(!kept_after("pnpm --filter app run test:fix"));
}
