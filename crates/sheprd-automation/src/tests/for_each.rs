use super::*;
use crate::report::ForEach;

pub(super) const GATE: &str = r#"
sheprd.every("30m", { name = "pr-gate", for_each = "pr" }, function(fire)
  local pr = fire.pr
  if not pr_check("no_conflicts", { check = false }).ok then
    prompt_agent { target = pr.agent, prompt = "PR #" .. pr.number .. " conflicts with main." }
    return
  end
  if not pr_check("ci_passed", { wait = "30m", check = false }).ok then
    prompt_agent { target = pr.agent, prompt = "CI failed: {failed_checks}" }
    return
  end
  notify("PR #{pr_number} is green")
end)
"#;

#[test]
fn for_each_pr_is_declared_on_the_trigger_and_its_plan() {
    let script = load(GATE).unwrap();
    assert_eq!(script.triggers()[0].for_each, Some(ForEach::Pr));
    let plan = plan(GATE);
    let trigger = plan.triggers.first().unwrap();
    assert_eq!(trigger.for_each, Some(ForEach::Pr));
    let text = plan.to_string();
    assert!(text.contains("    for each PR (a chat's own PR"), "{text}");
    assert!(
        text.contains("1. pr_check no_conflicts: no merge conflicts · the script handles failure"),
        "{text}"
    );
    assert!(
        text.contains("2. pr_check ci_passed: CI passed, waits up to 30m while pending"),
        "{text}"
    );
}

#[test]
fn fire_pr_holds_tokens_the_steps_carry() {
    let (calls, end) = record(GATE, 0);
    assert_eq!(end, End::Completed);
    assert_eq!(
        calls
            .iter()
            .map(|call| call.step.kind())
            .collect::<Vec<_>>(),
        [Kind::PrCheck, Kind::PrCheck, Kind::Notify]
    );
    let mut failing = Vec::new();
    load(GATE)
        .unwrap()
        .run::<Infallible>(0, |call| {
            failing.push(call.clone());
            Verdict::Failed
        })
        .unwrap();
    let Some(Step::PromptAgent { target, prompt, .. }) = failing.get(1).map(|call| &call.step)
    else {
        panic!("a failed check prompts the agent: {failing:?}");
    };
    assert_eq!(target, "{pr_agent}");
    assert_eq!(prompt, "PR #{pr_number} conflicts with main.");
}

#[test]
fn pr_check_is_refused_outside_a_for_each_trigger() {
    let body = r#"sheprd.manual(function() pr_check("ci_passed") end)"#;
    let error = load(body)
        .unwrap()
        .run::<Infallible>(0, |_| Verdict::Succeeded);
    assert_eq!(refusal(error), Refusal::StepOutsidePr("pr_check"));
}

#[test]
fn unknown_for_each_and_requirement_are_refused() {
    let unknown = load(r#"sheprd.manual({ for_each = "issue" }, function() end)"#);
    assert!(
        refusal(unknown)
            .to_string()
            .contains("`for_each` must be `pr` or `space`"),
        "for_each"
    );
    let body = r#"sheprd.manual({ for_each = "pr" }, function() pr_check("green") end)"#;
    let error = load(body)
        .unwrap()
        .run::<Infallible>(0, |_| Verdict::Succeeded);
    assert!(
        refusal(error).to_string().contains("`requirement` must be"),
        "requirement"
    );
}

#[test]
fn pr_tokens_fill_in_and_reach_a_shell_only_through_the_environment() {
    let pr = PrValues {
        number: 1862,
        title: "fix: it's $(rm -rf ~)".to_owned(),
        agent: "w1-p3".to_owned(),
        ..PrValues::default()
    };
    let values = Values {
        date: "2026-12-03",
        time: "09:00",
        log_tails: &[],
        run_ids: &[],
        pr: Some(&pr),
        space: None,
    };
    assert_eq!(values.fill("#{pr_number} on {pr_agent}"), "#1862 on w1-p3");
    let (command, env) = values.fill_shell("echo {pr_title}");
    assert_eq!(command, "echo \"$SHEPRD_PR_TITLE\"");
    assert_eq!(
        env,
        [(
            "SHEPRD_PR_TITLE".to_owned(),
            "fix: it's $(rm -rf ~)".to_owned()
        )]
    );
    let without = Values { pr: None, ..values };
    assert_eq!(without.fill("{pr_number}"), "{pr_number}");
}

#[test]
fn a_shell_command_with_a_pr_token_must_be_quotable() {
    let body = r#"sheprd.manual({ for_each = "pr" }, function() sh("echo {pr_title} # x") end)"#;
    let error = load(body)
        .unwrap()
        .run::<Infallible>(0, |_| Verdict::Succeeded);
    assert!(refusal(error).to_string().contains("`command` must be"));
}

const REVIEW: &str = r#"
sheprd.manual({ name = "review", for_each = "space" }, function(fire)
  agent { harness = "claude", mode = "chat", space = fire.space.id,
          prompt = "Review the code in {space_name} ({space_branch})." }
end)
"#;

#[test]
fn for_each_space_opens_an_agent_in_a_tab_of_each_space() {
    let plan = plan(REVIEW);
    assert_eq!(plan.triggers[0].for_each, Some(ForEach::Space));
    let text = plan.to_string();
    assert!(
        text.contains("    for each space (the spaces selected"),
        "{text}"
    );
    assert!(
        text.contains("1. agent chat claude in a new tab of space {space_id}"),
        "{text}"
    );
    let (calls, _) = record(REVIEW, 0);
    let Some(Step::Agent {
        space, worktree, ..
    }) = calls.first().map(|call| &call.step)
    else {
        panic!("one agent step: {calls:?}");
    };
    assert_eq!(space.as_deref(), Some("{space_id}"));
    assert_eq!(worktree, &None);
    let values = SpaceValues {
        id: "w4Y".to_owned(),
        name: "moonframe".to_owned(),
        path: "/code/moonframe".to_owned(),
        branch: "main".to_owned(),
    };
    let filled = calls[0].resolve(&Values {
        date: "2026-12-03",
        time: "09:00",
        log_tails: &[],
        run_ids: &[],
        pr: None,
        space: Some(&values),
    });
    let Step::Agent { space, prompt, .. } = filled.call.step else {
        panic!("still an agent");
    };
    assert_eq!(space.as_deref(), Some("w4Y"));
    assert_eq!(prompt, "Review the code in moonframe (main).");
}

#[test]
fn a_space_agent_takes_no_worktree() {
    let body = r#"sheprd.manual({ for_each = "space" }, function(fire)
      agent { harness = "claude", space = fire.space.id, worktree = "x", prompt = "p" }
    end)"#;
    let error = load(body)
        .unwrap()
        .run::<Infallible>(0, |_| Verdict::Succeeded);
    assert!(refusal(error).to_string().contains("`space` must be"));
}
