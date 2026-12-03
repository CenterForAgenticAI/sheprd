#![allow(clippy::unwrap_used)]

use super::{scan::duration, *};

fn poll(command: &str) -> Option<Poll> {
    Poll::of(command)
}

/// `text` without the marks Fluent isolates each value with.
fn bare(text: impl AsRef<str>) -> String {
    text.as_ref().replace(['\u{2068}', '\u{2069}'], "")
}

#[core::prelude::v1::test]
fn a_ci_loop_says_which_checks_how_often_and_for_how_long() {
    let command = r#"export GH_TOKEN="$(gh auth token --user penso)"; for i in $(seq 1 9); do sleep 60; out=$(gh pr checks 1827 --repo sheprd-labs/sheprd 2>&1 | cut -f1,2); echo "$out" | grep -q $'\tfail' && break; echo "$out" | grep -q $'\tpending' || break; done; echo "$out" | grep -vE $'\t(pass|skipping)$'"#;
    let poll = poll(command).unwrap();
    assert_eq!(
        poll,
        Poll {
            target: Target::Checks(Some(1827)),
            every_ms: Some(60_000),
            limit_ms: Some(540_000),
        }
    );
    assert_eq!(bare(poll.text()), "Waiting for CI checks on #1827");
    assert_eq!(poll.cadence().map(bare).as_deref(), Some("every 1m"));
}

#[core::prelude::v1::test]
fn a_pause_before_the_loop_adds_to_its_limit() {
    let poll =
        poll("sleep 30; for i in {1..5}; do gh run view 42 --json status; sleep 2m; done").unwrap();
    assert_eq!(poll.target, Target::Run(Some("42".into())));
    assert_eq!(poll.every_ms, Some(120_000));
    assert_eq!(poll.limit_ms, Some(30_000 + 5 * 120_000));
}

#[core::prelude::v1::test]
fn an_open_loop_has_no_limit_unless_a_timeout_sets_one() {
    let poll = poll("until curl -sf http://localhost:8080/health?x=1; do sleep 2; done").unwrap();
    assert_eq!(poll.target, Target::Address("localhost:8080/health".into()));
    assert_eq!(poll.every_ms, Some(2000));
    assert_eq!(poll.limit_ms, None);
    assert_eq!(bare(poll.text()), "Waiting for localhost:8080/health");

    let poll = Poll::of("timeout 300 bash -c 'while ! nc -z db 5432; do sleep 1; done'").unwrap();
    assert_eq!(poll.target, Target::Address("db:5432".into()));
    assert_eq!(poll.limit_ms, Some(300_000));
}

#[core::prelude::v1::test]
fn a_command_that_watches_waits_without_a_sleep() {
    let poll = poll("gh pr checks 12 --watch --interval 30").unwrap();
    assert_eq!(poll.target, Target::Checks(Some(12)));
    assert_eq!(poll.every_ms, Some(30_000));
    assert_eq!(poll.limit_ms, None);

    assert_eq!(
        poll_target("gh run watch 9988 --exit-status"),
        Some(Target::Run(Some("9988".into())))
    );
    assert_eq!(
        poll_target("kubectl rollout status deploy/web > /dev/null"),
        Some(Target::Command("kubectl rollout status deploy/web".into()))
    );
}

fn poll_target(command: &str) -> Option<Target> {
    poll(command).map(|poll| poll.target)
}

#[core::prelude::v1::test]
fn a_long_pause_alone_waits_but_a_short_one_does_not() {
    let poll = poll("sleep 45 && gh pr view 7 --json state").unwrap();
    assert_eq!(poll.target, Target::Pull(7));
    assert_eq!(poll.every_ms, None);
    assert_eq!(poll.limit_ms, Some(45_000));

    assert_eq!(poll_target("sleep 2m"), Some(Target::Pause));
    assert_eq!(poll_target("sleep 1 && ls"), None);
}

#[core::prelude::v1::test]
fn what_runs_before_the_wait_is_not_what_it_waits_for() {
    assert_eq!(
        poll_target("cargo build && sleep 15 && test -f target/out.log"),
        Some(Target::Path("target/out.log".into()))
    );
    assert_eq!(
        poll_target("while true; do ./check.sh --quiet; sleep $DELAY; done"),
        Some(Target::Command("./check.sh --quiet".into()))
    );
}

#[core::prelude::v1::test]
fn ordinary_commands_do_not_wait() {
    for command in [
        "cargo test -p sheprd-gpui",
        "grep -rn sleep src",
        "for f in *.rs; do wc -l $f; done",
        "gh pr checks 1827",
        "echo 'sleep 60'x",
        "",
    ] {
        assert_eq!(poll(command), None, "{command}");
    }
}

#[core::prelude::v1::test]
fn reading_is_bounded() {
    let long = format!(
        "for i in $(seq 1 3); do sleep 5; {} done",
        "x; ".repeat(10_000)
    );
    assert!(poll(&long).is_some());
    let huge = format!("{}; sleep 60", "é".repeat(5000));
    // The pause lies past what is read.
    assert_eq!(poll(&huge), None);
    assert_eq!(duration("1e400"), None);
    assert_eq!(duration("-5"), None);
    assert_eq!(duration("1.5m"), Some(90_000));
}

#[core::prelude::v1::test]
fn spans_read_briefly() {
    assert_eq!(bare(span(30_000)), "30s");
    assert_eq!(bare(span(300_000)), "5m");
    assert_eq!(bare(span(90_000)), "1m 30s");
    assert_eq!(bare(span(7_200_000)), "2h");
}

#[core::prelude::v1::test]
fn a_shell_run_by_its_path_is_read_through() {
    assert_eq!(
        poll_target("/bin/zsh -lc 'gh pr checks 1827 --watch'"),
        Some(Target::Checks(Some(1827)))
    );
    assert_eq!(
        poll_target("/bin/zsh -l -c 'gh pr checks 1827 -w'"),
        Some(Target::Checks(Some(1827)))
    );
    assert_eq!(
        poll_target("env GH_TOKEN=x /bin/bash -o pipefail -c 'sleep 60'"),
        Some(Target::Pause)
    );
    assert_eq!(poll_target("/bin/bash -c 'sleep 60'"), Some(Target::Pause));
    assert_eq!(poll_target("/bin/bash -c 'cargo test'"), None);
    assert_eq!(poll_target("bash --exec 'sleep 60'"), None);
}

#[core::prelude::v1::test]
fn quoted_text_comments_and_heredocs_are_not_commands() {
    assert_eq!(
        poll(r"printf '%s\n' 'echo ready; sleep 60; gh pr checks 1827' > wait.sh && cargo test"),
        None
    );
    assert_eq!(poll(r#"git commit -m "fix: wait (sleep 60) for CI""#), None);
    assert_eq!(
        poll("# for i in $(seq 1 5); do sleep 60; gh pr checks 1827; done\ncargo test"),
        None
    );
    assert_eq!(
        poll(
            "cat <<'EOF' > wait.sh\nfor i in $(seq 1 9); do\n  sleep 60\n  gh pr checks 1827\ndone\nEOF\ncargo test"
        ),
        None
    );
    // A redirection's `&` and a `${…}` stay inside their words.
    let poll =
        poll("while true; do sleep ${DELAY:-30}; gh run view 5 2>&1 | tail -1; done").unwrap();
    assert_eq!(poll.target, Target::Run(Some("5".into())));
}

#[core::prelude::v1::test]
fn double_quoted_command_substitutions_are_read_but_literals_are_not() {
    // Greptile's case: double-quoted `$(...)` inside an assignment.
    let found = poll(
        r#"while true; do sleep 60; out="$(gh pr checks 1827)"; echo "$out" | grep -q pending || break; done"#,
    )
    .unwrap();
    assert_eq!(found.target, Target::Checks(Some(1827)));
    assert_eq!(found.every_ms, Some(60_000));

    // Double-quoted `$(...)` in a `while` condition.
    let found = poll(
        r#"while [ "$(gh pr view 42 --json state -q .state)" != "MERGED" ]; do sleep 30; done"#,
    )
    .unwrap();
    assert_eq!(found.target, Target::Pull(42));
    assert_eq!(found.every_ms, Some(30_000));

    // Single-quoted or escaped `$(...)` stays literal, and arithmetic `$((...))`
    // does not steal the check's command name.
    assert_eq!(poll("echo '$(sleep 60; gh pr checks 1827)'"), None);
    assert_eq!(poll(r#"echo "\$(sleep 60; gh pr checks 1827)""#), None);
    assert_eq!(
        poll(r#"echo "$(printf '%s\n' 'sleep 60; gh pr checks 1827')""#),
        None
    );
    let found = poll(r#"while true; do sleep 5; echo "$((count + 1))"; ./check.sh; done"#).unwrap();
    assert_eq!(found.target, Target::Command("./check.sh".into()));

    // A shell wrapper's double-quoted script is not counted twice.
    let found = poll(r#"bash -c "echo $(sleep 60)""#).unwrap();
    assert_eq!(found.limit_ms, Some(60_000));

    // A per-check `timeout` inside a loop (quoted or unquoted) does not set
    // the whole loop's bound, while an outer `timeout` still does.
    let found =
        poll(r#"while true; do sleep 30; out="$(timeout 5 gh pr checks 1827)"; done"#).unwrap();
    assert_eq!(found.target, Target::Checks(Some(1827)));
    assert_eq!(found.every_ms, Some(30_000));
    assert_eq!(found.limit_ms, None);
    let found = poll(
        r#"timeout 300 bash -c 'while true; do sleep 30; out="$(timeout 5 gh pr checks 1827)"; done'"#,
    )
    .unwrap();
    assert_eq!(found.target, Target::Checks(Some(1827)));
    assert_eq!(found.limit_ms, Some(300_000));
    let found = poll("sleep 30; timeout 5 gh pr view 7").unwrap();
    assert_eq!(found.target, Target::Pull(7));
    assert_eq!(found.limit_ms, Some(30_000));
    // A timeout around a waiting loop after an earlier pause still bounds the
    // wait and includes that earlier pause; a timeout around a non-waiting
    // command before a pause does not cap the later pause.
    let found = poll(
        "sleep 1; timeout 300 bash -c 'for i in {1..60}; do sleep 10; gh pr checks 1827; done'",
    )
    .unwrap();
    assert_eq!(found.target, Target::Checks(Some(1827)));
    assert_eq!(found.limit_ms, Some(301_000));
    let found = poll("timeout 5 bash -c 'cargo test'; sleep 60").unwrap();
    assert_eq!(found.limit_ms, Some(60_000));
    let found = poll("timeout 30 sleep 60").unwrap();
    assert_eq!(found.limit_ms, Some(30_000));
    // Counted sleeps are not an upper bound when each iteration also watches.
    let found =
        poll("timeout 300 bash -c 'for i in {1..3}; do gh pr checks 42 --watch; sleep 10; done'")
            .unwrap();
    assert_eq!(found.target, Target::Checks(Some(42)));
    assert_eq!(found.limit_ms, Some(300_000));
    let found = poll("for i in {1..3}; do gh pr checks 42 --watch; sleep 10; done").unwrap();
    assert_eq!(found.limit_ms, None);

    // A quoted `"$(seq 1 9)"` expands to a single item in the shell, not nine
    // iterations, while an unquoted `$(seq 1 9)` inside a substituted loop
    // still counts.
    let found = poll(r#"for i in "$(seq 1 9)"; do sleep 60; gh pr checks 1827; done"#).unwrap();
    assert_eq!(found.target, Target::Checks(Some(1827)));
    assert_eq!(found.every_ms, Some(60_000));
    assert_eq!(found.limit_ms, None);
    let found =
        poll(r#"out="$(for i in $(seq 1 9); do sleep 60; gh pr checks 1827; done)""#).unwrap();
    assert_eq!(found.target, Target::Checks(Some(1827)));
    assert_eq!(found.limit_ms, Some(540_000));
}

#[core::prelude::v1::test]
fn option_values_are_not_the_number() {
    assert_eq!(
        poll_target("gh pr checks --watch --interval 30 1827"),
        Some(Target::Checks(Some(1827)))
    );
    assert_eq!(
        poll_target("gh pr checks --watch -- 1827"),
        Some(Target::Checks(Some(1827)))
    );
    assert_eq!(
        poll_target("gh run watch -i 30 -R o/r 9988"),
        Some(Target::Run(Some("9988".into())))
    );
    assert_eq!(
        poll_target("sleep 20; gh pr view --json state -q .state 7"),
        Some(Target::Pull(7))
    );
    let zero_interval = poll("gh pr checks --watch --interval 0 1827").unwrap();
    assert_eq!(zero_interval.every_ms, None);
}

#[core::prelude::v1::test]
fn a_loop_that_ended_is_not_the_wait() {
    // It only works, then the command pauses once.
    let poll = poll(r#"for i in $(seq 1 3); do echo "$i"; done; sleep 60"#).unwrap();
    assert_eq!(poll.every_ms, None);
    assert_eq!(poll.limit_ms, Some(60_000));
    assert_eq!(poll.target, Target::Pause);
    // A loop that waited keeps its count, and what follows reads its result.
    let poll =
        Poll::of("for i in {1..3}; do sleep 10; gh pr checks 4; done; sleep 30; ./report.sh")
            .unwrap();
    assert_eq!(poll.every_ms, Some(10_000));
    assert_eq!(poll.limit_ms, Some(30_000));
    assert_eq!(poll.target, Target::Checks(Some(4)));
    // A count inside the body is not the loop's.
    let poll = Poll::of("while true; do seq 1 5; sleep 3; done").unwrap();
    assert_eq!(poll.limit_ms, None);
    // A nested loop right after `do` must not close the outer loop early.
    let poll = Poll::of(
        "while true; do for i in $(seq 1 3); do echo \"$i\"; done; sleep 10; gh pr checks 1827; done",
    )
    .unwrap();
    assert_eq!(poll.every_ms, Some(10_000));
    assert_eq!(poll.limit_ms, None);
    assert_eq!(poll.target, Target::Checks(Some(1827)));
    // A loop prefixed by `then` still tracks its count and interval.
    let poll = Poll::of(
        "if test -f x; then for i in $(seq 1 3); do sleep 10; gh pr checks 1827; done; fi",
    )
    .unwrap();
    assert_eq!(poll.every_ms, Some(10_000));
    assert_eq!(poll.limit_ms, Some(30_000));
    assert_eq!(poll.target, Target::Checks(Some(1827)));
    // A loop whose check itself watches keeps its target after `done`.
    let poll = Poll::of("for id in 9988; do gh run watch 9988; done").unwrap();
    assert_eq!(poll.target, Target::Run(Some("9988".into())));
    assert_eq!(poll.limit_ms, None);
    // `local` / `export` without `=` do not become the check's command, and
    // URL credentials are not surfaced in the target.
    let poll = Poll::of(
        "while true; do local out; sleep 5; curl -sf https://user:secret@example.com/health; done",
    )
    .unwrap();
    assert_eq!(poll.target, Target::Address("example.com/health".into()));
    // `timeout 0` disables the timeout rather than setting a zero-second bound.
    let poll = Poll::of("timeout 0 bash -c 'while true; do sleep 5; done'").unwrap();
    assert_eq!(poll.limit_ms, None);
}
