use super::{facts, happened};
use sheprd_automation::report::{Reason, RunHook, RunState, RunSummary};

fn plain(text: String) -> String {
    text.replace(['\u{2068}', '\u{2069}'], "")
}

#[test]
fn the_line_says_what_github_said_happened() {
    let hook = |event: &str, action: &str, branch: &str| RunHook {
        event: event.into(),
        action: action.into(),
        branch: branch.into(),
        repo: "o/r".into(),
        ..RunHook::default()
    };
    let says = |hook: &RunHook| plain(happened(hook));
    assert_eq!(
        says(&hook("workflow_run", "failure", "main")),
        "CI failed on main"
    );
    assert_eq!(says(&hook("check_suite", "success", "")), "CI passed");
    assert_eq!(
        says(&hook("issues", "opened", "")),
        "issues opened",
        "other events keep GitHub's words"
    );
    // Not GitHub's: nothing is known, so nothing is claimed.
    assert_eq!(says(&hook("", "", "")), "");
}

#[test]
fn facts_leave_out_what_is_not_known() {
    let run = RunSummary {
        id: 212,
        script: "/r/ci.luau".into(),
        name: "ci".into(),
        trigger: 0,
        trigger_name: Some("main-ci".into()),
        reason: Reason::Webhook,
        scheduled: None,
        started_at: 1_000,
        finished_at: None,
        state: RunState::Running,
        detail: None,
        steps: 1,
        current_step: None,
        agents: 1,
        tokens: None,
        input: None,
        hook: None,
    };
    let facts = facts(&RunHook::default(), &run, 1_000 + 130);
    assert_eq!(facts.len(), 1, "{facts:?}");
    assert_eq!(plain(facts[0].clone()), "2 min ago");
}
