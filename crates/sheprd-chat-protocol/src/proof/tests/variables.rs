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
        // Past an alias of that name.
        "S=cargo; \\eval \"$X\"; $S test",
        "S=cargo; \\. ./env.sh; $S test",
        "S=cargo; \\source env.sh; $S test",
        "S=cargo; [ -s a ] && \\. ./env.sh; $S test",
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
        // Without a file from `mktemp`, this is one of the code's.
        "B=$(mktemp); rm -f ${B}src/a.rs",
        "B=$(mktemp); rm -f \"$B\"src/a.rs",
        "B=$(mktemp); mv $B src/a.rs",
        // What it holds may do anything.
        "B=$(mktemp); $B",
        "B=$(mktemp); sh $B",
    ] {
        assert!(!kept_after(command), "{command}");
    }
}

/// An agent writes the script, and the Board reads it as it draws.
#[test]
fn a_script_too_long_to_read_cheaply_follows_no_variable() {
    let padded = |bytes: usize| format!("S=cargo; $S test # {}", "x".repeat(bytes));
    assert_eq!(after_an_edit(&padded(1_000)), Verdict::Proven);
    assert_ne!(after_an_edit(&padded(64 * 1024)), Verdict::Proven);

    // A long value would grow the script by its length at each use.
    let valued = |bytes: usize| format!("A={}; cargo test -p $A", "x".repeat(bytes));
    let filled = |script: &str| {
        command::steps(script, false)
            .into_iter()
            .any(|step| matches!(step, Step::Check(found) if !found.words.contains('$')))
    };
    assert!(filled(&valued(256)));
    assert!(!filled(&valued(257)));
}

#[test]
fn a_variable_among_many_is_still_followed() {
    let others: String = (0..5_000).map(|n| format!("A{n}=1; ")).collect();
    assert_eq!(
        after_an_edit(&format!("{others}S=cargo; $S test")),
        Verdict::Proven
    );
}

#[test]
fn a_variable_the_shell_or_another_name_may_set_is_not_followed() {
    for command in [
        // `read` alone fills this one, and others the shell fills itself.
        "REPLY=cargo; read < runner.txt; $REPLY test",
        "MAPFILE=cargo; mapfile < runner.txt; $MAPFILE test",
        "OPTARG=cargo; getopts a: o; $OPTARG test",
        "PWD=cargo; cd echo; $PWD test",
        "RANDOM=cargo; $RANDOM test",
        // Named by a flag, or by what another variable holds.
        "S=cargo; printf -vS echo; $S test",
        "S=cargo; N=S; printf -v \"$N\" echo; $S test",
        "S=cargo; N=S; read -r $N < runner.txt; $S test",
        "S=cargo; N=S; export \"$N=echo\"; $S test",
        "S=cargo; declare -n N=S; N=echo; $S test",
        "S=cargo; read -raS < runner.txt; $S test",
        // Run before each command, in the same shell.
        "S=cargo; trap 'N=1; S=echo' DEBUG; $S test",
    ] {
        assert_ne!(after_an_edit(command), Verdict::Proven, "{command}");
    }
    for command in [
        // Printing one gives it nothing, and this runs once all is done.
        "S=cargo; printf '%s' \"$S\"; $S test",
        "S=cargo; trap 'rm -f /tmp/a' EXIT; $S test",
    ] {
        assert_eq!(after_an_edit(command), Verdict::Proven, "{command}");
    }
}

/// What a variable holds may be the command, name, or flag that sets another.
#[test]
fn a_variable_a_filled_in_command_may_set_is_not_followed() {
    for command in [
        "S=cargo; C=source; $C ./runner.env; $S test",
        "S=cargo; C=.; $C ./runner.env; $S test",
        "S=cargo; C=eval; \"$C\" \"$X\"; $S test",
        "S=cargo; C='source ./runner.env'; $C; $S test",
        "S=cargo; C=source; if true; then $C ./runner.env; fi; $S test",
        "S=cargo; C=read; N=S; $C $N < runner.txt; $S test",
        "S=cargo; C=read; $C -raS < runner.txt; $S test",
        "S=cargo; V=-vS; printf $V echo; $S test",
        "S=cargo; C=trap; $C 'S=echo' DEBUG; $S test",
        // Nobody here knows what these run.
        "S=cargo; $C ./runner.env; $S test",
        "S=cargo; \"${C}\" ./runner.env; $S test",
        "S=cargo; command $C ./runner.env; $S test",
        "S=cargo; A=1 $C ./runner.env; $S test",
        "S=cargo; C=$(cat name); $C ./runner.env; $S test",
        "S=cargo; $(cat name) ./runner.env; $S test",
        "S=cargo; case a in a) $C ./runner.env;; esac; $S test",
        "S=cargo; ${C:-/x} ./runner.env; $S test",
    ] {
        assert_ne!(after_an_edit(command), Verdict::Proven, "{command}");
    }
    for command in [
        "S=cargo; C=echo; $C a; $S test",
        // A path is of no command that sets one here.
        "S=cargo; $HOME/bin/a b; $S test",
        "S=cargo; ./$X/a b; $S test",
        "S=cargo; echo $C; $S test",
    ] {
        let proof = proof_of(command);
        assert!(
            proof.checks.contains(&(Check::Tests, Outcome::Passed)),
            "{command}"
        );
    }
}

/// The script itself says what these hold, but not which of it for certain.
#[test]
fn a_check_given_a_flag_a_variable_may_hold_is_none() {
    for command in [
        "F=--fix; $C; oxlint $F src",
        "F=--fix; $C; eslint \"$F\" src",
        "F=--fix; eval \"$X\"; eslint ${F} src",
        "F=src; F=--fix; eslint $F",
        "F=src; F+=' --fix'; eslint $F",
        "F=(--fix src); eslint \"${F[@]}\"",
        "export F=--fix; eslint $F src",
        "true && F=--fix; eslint ${F:-src}",
        "A=1; F=\"$(cat files) --fix\"; eslint $F",
        "F=--fix; $C; npx eslint $F src",
        "T=a; T=test:fix; make test $T",
        "F=--fix; $C; if eslint $F src; then echo a; fi",
        "F=--fix; $C; (eslint $F src)",
    ] {
        assert!(proof_of(command).checks.is_empty(), "{command}");
        assert!(!kept_after(command), "{command}");
    }
    for command in [
        // As unknown as it is without the script.
        "eslint $F",
        "F=$(git diff --name-only); eslint $F",
        // No flag.
        "F=~/a/b.ts; eslint $F",
        "F=\"$HOME/a.ts $HOME/b.ts\"; eslint $F",
        "F=--fix; $C; eslint src",
        "F=--fix; $C; eslint '$F'",
    ] {
        let checks = proof_of(command).checks;
        assert_eq!(checks, [(Check::Lint, Outcome::Passed)], "{command}");
    }
}

/// It is not credited, but the count may still be its own.
#[test]
fn a_count_may_be_of_a_check_given_an_uncertain_variable() {
    let passed = "      Tests  214 passed (214)";
    let ended = |command: &str| verdict(vec![edit("a.ts"), printed(command, OK, passed)]);
    for first in [
        "vitest run \"$P\" | tail",
        "(vitest run $P | tail)",
        "if vitest run $P | tail; then echo a; fi",
        "npx vitest run $P | tail",
    ] {
        let command = format!("P=a; P=b; {first}; vitest run c >/dev/null 2>&1 | tail");
        assert_eq!(ended(&command), Verdict::Unproven, "{command}");
    }
    // A linter prints none, and neither does what checks nothing.
    for first in ["oxlint $P", "echo $P"] {
        let command = format!("P=a; P=b; {first}; vitest run c | tail");
        assert_eq!(ended(&command), Verdict::Proven, "{command}");
    }
}

fn proof_of(command: &str) -> Proof {
    Proof::of(&transcript(vec![edit("a.rs"), run(command, OK)]))
}

#[test]
fn an_assignment_after_one_that_may_fail_is_not_certain() {
    assert_ne!(
        after_an_edit("B=$(mktemp) && S=cargo; $S test"),
        Verdict::Proven
    );
    assert_eq!(
        after_an_edit("B=$(mktemp); S=cargo && T=test; $S $T"),
        Verdict::Proven
    );
}

#[test]
fn a_quoted_dollar_in_a_written_path_is_no_variable() {
    for path in [
        "'$D/a.rs'",
        "'$D'/a.rs",
        "\\$D/a.rs",
        "\"\\$D/a.rs\"",
        "'$TMPDIR/a.rs'",
    ] {
        let command = format!("D=/tmp; cargo test && echo changed > {path}");
        assert_eq!(after_an_edit(&command), Verdict::Stale, "{command}");
    }
    for path in ["$D/a.rs", "\"$D/a.rs\"", "\"$D\"/'a.rs'"] {
        let command = format!("D=/tmp; cargo test && echo changed > {path}");
        assert_eq!(after_an_edit(&command), Verdict::Proven, "{command}");
    }
    // The end of a here-document is read as it stands.
    assert!(!kept_after("cat <<'$E'\na\n$E\n./generate"));
}
