//! `sheprd.on_pr`: a pull request reaching a state on GitHub fires the
//! handler for it.
use super::*;
use crate::{PrEvent, PrScope, report::ForEach};

#[test]
fn on_pr_is_a_pr_trigger_on_failed_ci_by_default() {
    let script = load("sheprd.on_pr(function(fire) notify(fire.pr.url) end)").unwrap();
    let trigger = &script.triggers()[0];
    assert_eq!(trigger.for_each, Some(ForEach::Pr));
    assert_eq!(
        trigger.schedule,
        Schedule::PullRequest {
            on: PrEvent::CiFailed,
            prs: PrScope::WithAgent,
        }
    );
    let text = plan("sheprd.on_pr(function(fire) notify(fire.pr.url) end)").to_string();
    assert!(text.contains("when CI fails on a PR"), "{text}");
    assert!(text.contains("that have an opened agent"), "{text}");
}

#[test]
fn on_pr_takes_each_state_and_every_pull_request() {
    for on in [
        PrEvent::Approved,
        PrEvent::ChangesRequested,
        PrEvent::CheckFailed,
        PrEvent::CiFailed,
        PrEvent::CiPassed,
        PrEvent::Conflicts,
    ] {
        let body = format!(
            r#"sheprd.on_pr({{ on = "{}", prs = "all" }}, function(fire) end)"#,
            on.name()
        );
        assert_eq!(
            load(&body).unwrap().triggers()[0].schedule,
            Schedule::PullRequest {
                on,
                prs: PrScope::All,
            }
        );
        assert!(plan(&body).to_string().contains("every open PR"));
    }
}

#[test]
fn on_pr_binds_a_pr_action_and_may_batch() {
    let script = load(
        r#"
local fix = sheprd.action({ name = "fix", accepts = "pr" }, function(fire) end)
sheprd.on_pr { action = fix, on = "ci_failed" }
sheprd.on_pr { action = fix, on = "conflicts", name = "rebase" }
sheprd.on_pr({ batch = true, name = "digest" }, function(fire) notify("{batch_count}") end)
"#,
    )
    .unwrap();
    let triggers = script.triggers();
    assert_eq!(triggers.len(), 3);
    assert!(
        triggers
            .iter()
            .all(|trigger| trigger.for_each == Some(ForEach::Pr)
                && matches!(trigger.schedule, Schedule::PullRequest { .. }))
    );
    assert!(triggers[2].batch);
}

#[test]
fn on_pr_refuses_other_inputs_and_bad_options() {
    for body in [
        r#"sheprd.on_pr({ accepts = "space" }, function(fire) end)"#,
        r#"sheprd.on_pr({ on = "merged" }, function(fire) end)"#,
        r#"sheprd.on_pr({ prs = "forks" }, function(fire) end)"#,
        r#"sheprd.on_pr({ debounce = "30s" }, function(fire) end)"#,
        r#"sheprd.on_pr({ on = "ci_failed" })"#,
        r#"sheprd.action({ name = "s", accepts = "space" }, function(fire) end)
sheprd.on_pr { action = "s" }"#,
    ] {
        assert!(
            matches!(
                refusal(load(body)),
                Refusal::Invalid {
                    function: "sheprd.on_pr",
                    ..
                }
            ),
            "{body}"
        );
    }
}
