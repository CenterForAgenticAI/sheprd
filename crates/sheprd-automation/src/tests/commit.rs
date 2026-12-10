//! `sheprd.on_commit`: a space's new commit fires the handler once for it.
use super::*;
use crate::{CommitEvent, report::ForEach, tokens::Values};

const REVIEW: &str = r#"
sheprd.on_commit({ name = "review", debounce = "2m" }, function(fire)
  notify("Review {space_since}..{space_head} on {space_branch}: " .. fire.space.subject)
end)
"#;

#[test]
fn on_commit_is_a_space_trigger_with_a_debounce() {
    let script = load(REVIEW).unwrap();
    let trigger = &script.triggers()[0];
    assert_eq!(trigger.for_each, Some(ForEach::Space));
    assert_eq!(
        trigger.schedule,
        Schedule::Commit {
            on: CommitEvent::Commit,
            debounce: 120,
        }
    );
    let text = plan(REVIEW).to_string();
    assert!(
        text.contains("on every commit, 2m after the last one"),
        "{text}"
    );
}

#[test]
fn on_commit_defaults_to_commits_after_ninety_seconds_and_can_watch_pushes() {
    let script = load("sheprd.on_commit(function(fire) end)").unwrap();
    assert_eq!(
        script.triggers()[0].schedule,
        Schedule::Commit {
            on: CommitEvent::Commit,
            debounce: 90,
        }
    );
    let script = load(r#"sheprd.on_commit({ on = "push" }, function(fire) end)"#).unwrap();
    assert!(matches!(
        script.triggers()[0].schedule,
        Schedule::Commit {
            on: CommitEvent::Push,
            ..
        }
    ));
}

#[test]
fn on_commit_refuses_other_inputs_and_bad_options() {
    for body in [
        r#"sheprd.on_commit({ accepts = "pr" }, function(fire) end)"#,
        r#"sheprd.on_commit({ on = "merge" }, function(fire) end)"#,
        r#"sheprd.on_commit({ debounce = "1s" }, function(fire) end)"#,
        r#"sheprd.on_commit({ debounce = "2h" }, function(fire) end)"#,
        r#"sheprd.on_commit({ days = "daily" }, function(fire) end)"#,
    ] {
        assert!(
            matches!(
                refusal(load(body)),
                Refusal::Invalid {
                    function: "sheprd.on_commit",
                    ..
                }
            ),
            "{body}"
        );
    }
}

#[test]
fn on_commit_binds_a_space_action_and_refuses_others() {
    let bound = load(
        r#"
local review = sheprd.action({ name = "review", accepts = "space" }, function(fire) end)
sheprd.on_commit { action = review, on = "push" }
"#,
    )
    .unwrap();
    let trigger = &bound.triggers()[0];
    assert_eq!(trigger.for_each, Some(ForEach::Space));
    assert!(matches!(trigger.schedule, Schedule::Commit { .. }));
    let refused = load(
        r#"
local gate = sheprd.action({ name = "gate", accepts = "pr" }, function(fire) end)
sheprd.on_commit { action = gate }
"#,
    );
    assert!(matches!(
        refusal(refused),
        Refusal::Invalid {
            function: "sheprd.on_commit",
            ..
        }
    ));
}

#[test]
fn fire_space_carries_the_commit_tokens() {
    let (calls, end) = record(REVIEW, 0);
    assert_eq!(end, End::Completed);
    let space = SpaceValues {
        path: "/code/green-harbor".to_owned(),
        branch: "feat/review".to_owned(),
        head: "9d10b4e00000000000000000000000000000000f".to_owned(),
        subject: "fix: bound reads".to_owned(),
        since: "a41c9e2".to_owned(),
        ..SpaceValues::default()
    };
    let filled = calls[0].resolve(&Values {
        space: Some(&space),
        ..Values::default()
    });
    let Step::Notify { text } = filled.call.step else {
        panic!("{:?}", filled.call.step);
    };
    assert_eq!(
        text,
        "Review a41c9e2..9d10b4e00000000000000000000000000000000f on feat/review: fix: bound reads"
    );
    assert_eq!(
        Values {
            space: Some(&space),
            ..Values::default()
        }
        .fill("{space_head_short}"),
        "9d10b4e"
    );
}

#[test]
fn on_commit_refuses_a_batch_action() {
    let refused = load(
        r#"
local all = sheprd.action({ name = "all", accepts = "space", batch = true }, function(fire) end)
sheprd.on_commit { action = all }
"#,
    );
    assert!(matches!(
        refusal(refused),
        Refusal::Invalid {
            function: "sheprd.on_commit",
            ..
        }
    ));
}

#[test]
fn read_only_agents_are_chats_in_an_existing_checkout() {
    let (calls, _) = record(
        r#"sheprd.on_commit(function(fire)
  agent { harness = "claude", mode = "chat", cwd = fire.space.path, read_only = true, prompt = "p" }
end)"#,
        0,
    );
    assert!(matches!(
        calls[0].step,
        Step::Agent {
            read_only: true,
            ..
        }
    ));
    assert!(
        calls[0]
            .to_string()
            .starts_with("agent read-only chat claude")
    );
    for body in [
        r#"sheprd.manual(function() agent { harness = "claude", cwd = "/w", read_only = true, prompt = "p" } end)"#,
        r#"sheprd.manual(function() agent { harness = "claude", mode = "chat", read_only = true, prompt = "p" } end)"#,
    ] {
        let script = load(body).unwrap();
        let error = script
            .run::<Infallible>(0, |_| Verdict::Succeeded)
            .unwrap_err();
        assert!(
            matches!(
                error.refusal(),
                Some(Refusal::Invalid {
                    function: "agent",
                    ..
                })
            ),
            "{body}: {error}"
        );
    }
}
