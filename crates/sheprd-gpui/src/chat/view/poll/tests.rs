#![allow(clippy::unwrap_used)]

use super::*;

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
