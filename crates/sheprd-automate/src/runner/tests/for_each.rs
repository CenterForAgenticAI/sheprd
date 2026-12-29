//! `for_each = "pr"` runs: one pass per open pull request with an agent, or
//! only the one of the pane a chat started the run for.

use super::*;
use crate::{drive::Drive, herdr::Herdr};
use sheprd_automation::report::RunInput;
use std::{fs, os::unix::fs::PermissionsExt};

fn write_executable(path: &std::path::Path, body: &str) {
    fs::write(path, body).unwrap();
    let mut perms = fs::metadata(path).unwrap().permissions();
    perms.set_mode(0o755);
    fs::set_permissions(path, perms).unwrap();
}

/// A pull request node as GitHub answers it: `failed` names a failed check.
fn node(number: u64, branch: &str, failed: Option<&str>) -> String {
    let checks = match failed {
        Some(name) => format!(
            r#"{{ "__typename": "CheckRun", "name": "{name}", "status": "COMPLETED", "conclusion": "FAILURE" }}"#
        ),
        None => r#"{ "__typename": "CheckRun", "name": "ci", "status": "COMPLETED", "conclusion": "SUCCESS" }"#
            .to_owned(),
    };
    let sha = format!("{number:0>40}");
    let state = if failed.is_some() {
        "FAILURE"
    } else {
        "SUCCESS"
    };
    format!(
        r#"{{
  "state": "OPEN", "number": {number}, "title": "PR {number}",
  "url": "https://github.com/org/app/pull/{number}",
  "headRefName": "{branch}", "headRefOid": "{sha}", "isCrossRepository": false,
  "headRepositoryOwner": {{ "login": "org" }}, "baseRepository": {{ "owner": {{ "login": "org" }} }},
  "reviewDecision": "APPROVED", "mergeStateStatus": "CLEAN",
  "commits": {{ "nodes": [{{ "commit": {{ "statusCheckRollup": {{ "state": "{state}", "contexts": {{ "nodes": [{checks}] }} }} }} }}] }},
  "comments": {{ "nodes": [
    {{ "id": "g{number}", "updatedAt": "2026-12-01T10:00:00Z", "body": "Confidence Score: 5/5\\nLast reviewed commit: [x](https://github.com/org/app/commit/{sha})", "author": {{ "__typename": "Bot", "login": "greptile-apps" }} }}
  ] }},
  "reviews": {{ "nodes": [] }}
}}"#
    )
}

use crate::settings::Settings;
use std::path::PathBuf;

struct Host {
    fixture: Fixture,
    repo: PathBuf,
    calls: PathBuf,
    settings: Settings,
    drive: Drive,
}

/// A repository with PR #10 (green) and #12 (lint failing), each with an
/// idle agent in its own worktree: panes p10 and p12.
fn host() -> Host {
    let fixture = Fixture::new();
    let repo = fixture.repo();
    git(
        &repo,
        &["remote", "add", "origin", "https://github.com/org/app.git"],
    );
    let mut panes = Vec::new();
    for number in [10, 12] {
        let worktree = fixture.root().join(format!("wt-{number}"));
        let branch = format!("feat/pr{number}");
        git(
            &repo,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                &branch,
                worktree.to_str().unwrap(),
            ],
        );
        panes.push(format!(
            r#"{{"pane_id":"p{number}","cwd":"{}","branch":"{branch}","agent":"claude","agent_status":"idle"}}"#,
            worktree.display()
        ));
    }
    let calls = fixture.root().join("calls.txt");
    let herdr = fixture.root().join("fake-herdr");
    write_executable(
        &herdr,
        &format!(
            r#"#!/bin/sh
echo "$*" >> '{calls}'
case "$*" in
  *"status server"*) echo '{{"status":"running","running":true}}' ;;
  *"workspace list"*) echo '{{"id":"1","result":{{"workspaces":[]}}}}' ;;
  *"pane list"*) echo '{{"id":"1","result":{{"panes":[{panes}]}}}}' ;;
  *"agent prompt"*) echo '{{"id":"1","result":{{"type":"agent_prompted"}}}}' ;;
  *) echo '{{"id":"1","error":{{"code":"unknown","message":"not faked"}}}}' >&2; exit 1 ;;
esac
"#,
            calls = calls.display(),
            panes = panes.join(","),
        ),
    );
    let green = node(10, "feat/pr10", None);
    let failing = node(12, "feat/pr12", Some("lint"));
    let gh = fixture.root().join("fake-gh");
    write_executable(
        &gh,
        &format!(
            r#"#!/bin/sh
case "$*" in
  *number=10*) printf '%s' '{{"data":{{"repository":{{"pullRequest":{green}}}}}}}' ;;
  *number=12*) printf '%s' '{{"data":{{"repository":{{"pullRequest":{failing}}}}}}}' ;;
  *) printf '%s' '{{"data":{{"repository":{{"pullRequests":{{"pageInfo":{{"hasNextPage":false,"endCursor":null}},"nodes":[{green},{failing}]}}}}}}}}' ;;
esac
"#
        ),
    );
    let drive = Drive::Herdr(Herdr::new(Some(herdr.clone()), None));
    let mut settings = fixture.settings();
    settings.herdr = Some(herdr);
    settings.gh = Some(gh);
    Host {
        fixture,
        repo,
        calls,
        settings,
        drive,
    }
}

const GATE: &str = r#"
sheprd.caps { agents_per_run = 2, tokens_per_day = 1_000_000, wall_time = "1h" }
sheprd.manual({ name = "gate", for_each = "pr" }, function(fire)
  if not pr_check("ci_passed", { check = false }).ok then
    prompt_agent { target = fire.pr.agent, prompt = "Fix CI on #{pr_number}: {failed_checks}" }
    return
  end
  pr_check("greptile_5")
end)
"#;

fn run_gate(host: &Host, pane: Option<&str>) -> (i64, Ended) {
    let script = host.repo.join(".herdr/automations/gate.luau");
    fs::write(&script, GATE).unwrap();
    let source = Source::read(&script).unwrap();
    let path = script.to_string_lossy().into_owned();
    let run = host
        .fixture
        .store()
        .start_run(&NewRun {
            path: path.clone(),
            name: source.name.clone(),
            trigger: 0,
            trigger_name: Some("gate".to_owned()),
            reason: Reason::Manual,
            scheduled: None,
            hash: source.hash.clone(),
            started_at: now(),
            input: pane.map(RunInput::pr_pane),
        })
        .unwrap()
        .unwrap();
    let job = Job {
        on_pr: false,
        by_hand: false,
        hook: None,
        run,
        path,
        repo: Some(host.repo.clone()),
        source,
        worktree: None,
        trigger: 0,
        date: "2026-12-03".to_owned(),
        time: "09:00".to_owned(),
        input: pane.map(RunInput::pr_pane),
        stop: Arc::new(AtomicBool::new(false)),
    };
    let ended = execute(
        &host.fixture.paths,
        &host.settings,
        &host.drive,
        &Arc::default(),
        &job,
    )
    .unwrap();
    (run, ended)
}

fn summaries(host: &Host, run: i64) -> Vec<(String, StepState)> {
    host.fixture
        .store()
        .steps(run)
        .unwrap()
        .into_iter()
        .map(|step| (step.summary, step.state))
        .collect()
}

#[test]
fn every_open_pr_with_an_agent_gets_its_own_pass() {
    let host = host();
    let (run, ended) = run_gate(&host, None);
    assert_eq!(ended.state, RunState::Completed, "{:?}", ended.detail);
    let steps = summaries(&host, run);
    let lines = steps
        .iter()
        .map(|(summary, _)| summary.as_str())
        .collect::<Vec<_>>();
    assert_eq!(lines.len(), 4, "{lines:?}");
    assert!(
        lines[0].starts_with("#10 · pr_check ci_passed"),
        "{lines:?}"
    );
    assert!(
        lines[1].starts_with("#10 · pr_check greptile_5"),
        "{lines:?}"
    );
    assert!(
        lines[2].starts_with("#12 · pr_check ci_passed"),
        "{lines:?}"
    );
    assert!(lines[3].starts_with("#12 · prompt_agent p12"), "{lines:?}");
    assert_eq!(steps[2].1, StepState::Failed);
    let logged = fs::read_to_string(&host.calls).unwrap();
    assert!(logged.contains("Fix CI on #12: lint"), "{logged}");
    assert!(!logged.contains("#10"), "{logged}");
}

#[test]
fn a_pane_limits_the_run_to_its_own_pr() {
    let host = host();
    let (run, ended) = run_gate(&host, Some("p12"));
    assert_eq!(ended.state, RunState::Completed, "{:?}", ended.detail);
    let steps = summaries(&host, run);
    assert_eq!(steps.len(), 2, "{steps:?}");
    assert!(
        steps
            .iter()
            .all(|(summary, _)| summary.starts_with("#12 · "))
    );
    assert_eq!(
        host.fixture.store().run(run).unwrap().unwrap().input,
        Some(RunInput::pr_pane("p12"))
    );

    let (_, none) = run_gate(&host, Some("p99"));
    assert_eq!(none.state, RunState::Completed);
    assert_eq!(
        none.detail.as_deref(),
        Some("no open pull request has the agent in pane p99")
    );
}

const REVIEW: &str = r#"
sheprd.caps { agents_per_run = 3, tokens_per_day = 1_000_000, wall_time = "1h" }
sheprd.manual({ name = "review", for_each = "space" }, function(fire)
  agent { harness = "claude", space = fire.space.id, prompt = "Review the code in {space_name}" }
end)
"#;

/// Spaces w1 (app) and w2 (docs), whose new tabs' panes are w1-9 and w2-9.
fn spaces_host() -> (Fixture, PathBuf, PathBuf, Settings, Drive) {
    let fixture = Fixture::new();
    let repo = fixture.repo();
    let calls = fixture.root().join("space-calls.txt");
    let herdr = fixture.root().join("space-herdr");
    write_executable(
        &herdr,
        &format!(
            r#"#!/bin/sh
echo "$*" >> '{calls}'
case "$*" in
  *"status server"*) echo '{{"status":"running","running":true}}' ;;
  *"workspace list"*) echo '{{"id":"1","result":{{"workspaces":[{{"workspace_id":"w1","label":"app"}},{{"workspace_id":"w2","label":"docs"}}]}}}}' ;;
  *"tab create --workspace w1"*) echo '{{"id":"1","result":{{"type":"tab_created","root_pane":{{"pane_id":"w1-9"}}}}}}' ;;
  *"tab create --workspace w2"*) echo '{{"id":"1","result":{{"type":"tab_created","root_pane":{{"pane_id":"w2-9"}}}}}}' ;;
  *"agent start"*) echo '{{"id":"1","result":{{"type":"agent_started"}}}}' ;;
  *"agent prompt"*) echo '{{"id":"1","result":{{"type":"agent_prompted"}}}}' ;;
  *) echo '{{"id":"1","error":{{"code":"unknown","message":"not faked"}}}}' >&2; exit 1 ;;
esac
"#,
            calls = calls.display(),
        ),
    );
    let drive = Drive::Herdr(Herdr::new(Some(herdr.clone()), None));
    let mut settings = fixture.settings();
    settings.herdr = Some(herdr);
    (fixture, repo, calls, settings, drive)
}

#[test]
fn selected_spaces_each_get_a_new_tab_with_the_agent() {
    let (fixture, repo, calls, settings, drive) = spaces_host();
    let script = repo.join(".herdr/automations/review.luau");
    fs::write(&script, REVIEW).unwrap();
    let source = Source::read(&script).unwrap();
    let path = script.to_string_lossy().into_owned();
    let input = RunInput::spaces(["w2".to_owned(), "gone".to_owned(), "w1".to_owned()]);
    let run = fixture
        .store()
        .start_run(&NewRun {
            path: path.clone(),
            name: source.name.clone(),
            trigger: 0,
            trigger_name: Some("review".to_owned()),
            reason: Reason::Manual,
            scheduled: None,
            hash: source.hash.clone(),
            started_at: now(),
            input: Some(input.clone()),
        })
        .unwrap()
        .unwrap();
    let job = Job {
        on_pr: false,
        by_hand: false,
        hook: None,
        run,
        path,
        repo: Some(repo),
        source,
        worktree: None,
        trigger: 0,
        date: "2026-12-03".to_owned(),
        time: "09:00".to_owned(),
        input: Some(input),
        stop: Arc::new(AtomicBool::new(false)),
    };
    let ended = execute(&fixture.paths, &settings, &drive, &Arc::default(), &job).unwrap();
    assert_eq!(ended.state, RunState::Completed, "{:?}", ended.detail);
    assert_eq!(
        ended.detail.as_deref(),
        Some("no longer open, skipped: gone")
    );
    let steps = fixture.store().steps(run).unwrap();
    let summaries = steps
        .iter()
        .map(|step| step.summary.as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        summaries,
        [
            "docs · agent claude in a new tab of space w2, prompt 23 chars",
            "app · agent claude in a new tab of space w1, prompt 22 chars",
        ]
    );
    let logged = fs::read_to_string(&calls).unwrap();
    assert!(logged.contains("tab create --workspace w2"), "{logged}");
    assert!(
        logged.contains("agent prompt w2-9 Review the code in docs"),
        "{logged}"
    );
    assert!(
        logged.contains("agent prompt w1-9 Review the code in app"),
        "{logged}"
    );
    assert_eq!(fixture.store().run_agents(run).unwrap().len(), 2);
}
