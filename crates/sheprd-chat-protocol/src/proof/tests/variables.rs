//! Checks and scratch files a script names through its own variables.

use super::*;

const SHEPRD: &str = "/Applications/Sheprd.app/Contents/MacOS/sheprd";

/// A call of several lines, as a bridge shows it, that printed `output`.
fn call(text: &str, output: &str) -> Tool {
    let mut tool = script(text, OK);
    tool.content.push(ToolContent::Text {
        text: output.into(),
    });
    tool
}

fn after_an_edit(command: &str) -> Verdict {
    verdict(vec![edit("a.rs"), run(command, OK)])
}

#[test]
fn a_check_behind_a_literal_variable_counts() {
    let worker = format!(
        "S={SHEPRD}\nMS_HUB_TEST_WORKERS=1 $S chat rail run --name \"S tests\" -- \
         node_modules/.bin/vitest run a.test.ts b.test.ts 2>&1 | tail -60"
    );
    let passed = " Test Files  2 passed (2)\n      Tests  214 passed (214)\n";
    let failed = " Test Files  1 failed | 1 passed (2)\n      Tests  2 failed | 212 passed (214)\n";
    let ended = |output| verdict(vec![edit("a.ts"), call(&worker, output)]);
    assert_eq!(ended(passed), Verdict::Proven);
    assert_eq!(ended(failed), Verdict::Failed);
    assert_eq!(ended("Duration  3s"), Verdict::Unproven);

    for command in [
        "S=/x/sheprd; $S chat rail run --name T -- cargo test",
        "S=/x/sheprd && ${S} chat rail run --name T -- cargo test",
        "S='/x/sheprd'; \"$S\" chat rail run --name T -- cargo test",
        "sheprd=\"/x/sheprd\"; A=1; $sheprd chat rail run --name T -- cargo test",
        "cd app; B=./bin; $B/vitest run",
        "T='cargo test'; $T -p a",
        "S=cargo; for a in 1 2; do echo $a; done; $S test",
    ] {
        assert_eq!(after_an_edit(command), Verdict::Proven, "{command}");
    }
}

#[test]
fn a_variable_whose_value_is_not_certain_is_not_followed() {
    for command in [
        // From outside.
        "$S test",
        "S=$CARGO; $S test",
        "S=~/bin/cargo; $S test",
        // Worked out.
        "S=$(which cargo); $S test",
        "S=`which cargo`; $S test",
        "S=\"$(which cargo)\"; $S test",
        // Given another value, before or after.
        "S=cargo; S=echo; $S test",
        "S=echo; S=cargo; $S test",
        "S=cargo; S+=x; $S test",
        "S=cargo; read S; $S test",
        "S=cargo; read -r \"S\" < a; $S test",
        "S=cargo; unset S; $S test",
        "S=cargo; export S=echo; $S test",
        "S=cargo; printf -v S echo; $S test",
        "S=cargo; for S in echo true; do $S test; done; $S test",
        "S=cargo; f() { S=echo; }; f; $S test",
        "S=cargo; eval \"$X\"; $S test",
        "S=cargo; . ./env.sh; $S test",
        "S=cargo; if true; then . ./env.sh; fi; $S test",
        "S=cargo; source env.sh; $S test",
        "S=cargo; IFS=a; $S test",
        // Maybe never given, or given to another shell.
        "true && S=cargo; $S test",
        "true || S=cargo; $S test",
        "if true; then S=cargo; fi; $S test",
        "if true\nthen\nS=cargo\nfi\n$S test",
        "f() {\nS=cargo\n}\n$S test",
        "f ()\n{\nS=cargo\n}\n$S test",
        "case a in\nb)\nS=cargo\n;;\nesac\n$S test",
        "(S=cargo); $S test",
        "echo a | S=cargo; $S test",
        "S=cargo | cat; $S test",
        "S=cargo & $S test",
        "S=cargo true; $S test",
        "S=cargo $S test",
        "\"S=cargo\"; $S test",
        // Only used before it is given.
        "$S test; S=cargo",
        // Not what the shell puts there.
        "S=cargo; '$S' test",
        "S=cargo; \\$S test",
        "S=cargo; $Sx test",
        "S=cargo; $S[1] test",
        "S=cargo; ${S%o} test",
    ] {
        assert_ne!(after_an_edit(command), Verdict::Proven, "{command}");
        assert!(!kept_after(command), "{command}");
    }
}

#[test]
fn a_followed_variable_says_what_the_command_changes() {
    for command in [
        "S=/x/sheprd; $S lock release --all",
        "D=/tmp/run.x1; rg a src > \"$D/found\"; rm -rf $D",
        "G=git; $G status",
    ] {
        assert!(kept_after(command), "{command}");
    }
    for command in [
        "S=/x/sheprd; $S chat rail run --name T -- ./generate",
        "S=./generate; $S",
        "D=src; echo x > $D/a.rs",
        "F=--fix; eslint $F src",
        "F='--fix src'; eslint $F",
        "F=--fix; oxlint \"$F\" src",
        "T=a:lint:fix; npm run \"$T\"",
    ] {
        assert!(!kept_after(command), "{command}");
    }
}

#[test]
fn a_failure_ends_with_the_same_check_run_through_a_variable() {
    let through = "S=/x/sheprd; $S chat rail run --name T -- cargo test";
    let tools = |status| {
        vec![
            edit("a.rs"),
            run("/x/sheprd chat rail run --name T -- cargo test", FAILED),
            run(through, status),
        ]
    };
    assert_eq!(verdict(tools(OK)), Verdict::Proven);
    assert_eq!(verdict(tools(FAILED)), Verdict::Failed);
}

#[test]
fn removing_a_file_mktemp_made_keeps_a_check() {
    for command in [
        "B=$(mktemp); echo a > $B.info; rm -f $B $B.info",
        "D=\"$(mktemp -d)\"; ls > \"$D/a\"; rm -rf \"$D\"",
        "B=$(mktemp /tmp/a.XXXXXX); rm $B",
        "B=$(mktemp -t a); rm ${B}",
    ] {
        assert!(kept_after(command), "{command}");
    }
    for command in [
        // What these name is not known to be scratch.
        "rm -f $B",
        "B=$(cat list); rm -f $B",
        "B=$(mktemp src/a.XXXXXX); rm $B",
        "B=$(mktemp -p src); rm $B",
        "B=$(mktemp); B=src/a.rs; rm $B",
        "B=$(mktemp); read B; rm $B",
        "true && B=$(mktemp); rm $B",
        "D=$(mktemp -d); rm -rf $D/../src",
        "B=$(mktemp); rm -f $B src/a.rs",
        "B=$(mktemp); mv $B src/a.rs",
        // What it holds may do anything.
        "B=$(mktemp); $B",
        "B=$(mktemp); sh $B",
    ] {
        assert!(!kept_after(command), "{command}");
    }
}
