use super::super::automations::{ScheduleScope, pane_runs_for_chat, scheduled_for_chat};
use sheprd_automation::report::{
    Daemon, HostCaps, InputKind, PROTOCOL, Reason, RunInput, RunState, RunSummary, ScriptState,
    ScriptStatus, Status, Tokens, TriggerStatus,
};

fn status_with(scripts: Vec<ScriptStatus>, runs: Vec<RunSummary>) -> Status {
    Status {
        webhook_chats: Vec::new(),
        receiving: false,
        protocol: PROTOCOL,
        version: "0.1.0".into(),
        daemon: Daemon::default(),
        caps: HostCaps::default(),
        today: Tokens::default(),
        repos: Vec::new(),
        connected: Vec::new(),
        webhooks: Vec::new(),
        scripts,
        runs,
    }
}

fn script(
    name: &str,
    repo: Option<&str>,
    state: ScriptState,
    triggers: Vec<TriggerStatus>,
) -> ScriptStatus {
    ScriptStatus {
        path: format!("/scripts/{name}.luau"),
        name: name.into(),
        repo: repo.map(str::to_owned),
        hash: "h".into(),
        state,
        reason: None,
        caps: None,
        triggers,
        plan: None,
        last_run: None,
        running: None,
        tokens_today: None,
    }
}

fn trigger(
    index: usize,
    schedule: &str,
    next: Option<i64>,
    for_each: Option<InputKind>,
) -> TriggerStatus {
    TriggerStatus {
        index,
        name: None,
        title: None,
        schedule: schedule.into(),
        zone: "UTC".into(),
        next,
        for_each,
        batch: false,
    }
}

#[core::prelude::v1::test]
fn scheduled_for_chat_filters_repo_and_sorts_soonest_first() {
    let status = status_with(
        vec![
            script(
                "nightly",
                Some("/work/sheprd"),
                ScriptState::Active,
                vec![trigger(0, "daily at 03:00", Some(2_000), None)],
            ),
            script(
                "security-check",
                Some("/work/sheprd"),
                ScriptState::Active,
                vec![trigger(0, "every 30m", Some(1_300), Some(InputKind::Space))],
            ),
            script(
                "agent-health",
                None,
                ScriptState::Active,
                vec![trigger(0, "every 15m", Some(1_100), Some(InputKind::Pane))],
            ),
            script(
                "manual-only",
                Some("/work/sheprd"),
                ScriptState::Active,
                vec![trigger(0, "manual only", None, Some(InputKind::Pr))],
            ),
            script(
                "other-repo",
                Some("/work/other"),
                ScriptState::Active,
                vec![trigger(0, "every 5m", Some(1_050), None)],
            ),
            script(
                "issue-triage",
                Some("/work/sheprd"),
                ScriptState::Active,
                vec![trigger(0, "every 10m", Some(1_060), Some(InputKind::Issue))],
            ),
            script(
                "paused-one",
                Some("/work/sheprd"),
                ScriptState::Paused,
                vec![trigger(0, "every 5m", Some(1_010), None)],
            ),
        ],
        Vec::new(),
    );

    let wt = "/Users/me/.herdr/worktrees/sheprd/feat-rail";
    let entries = scheduled_for_chat(&status, Some(wt));
    let names: Vec<_> = entries.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["agent-health", "security-check", "nightly"]);
    assert_eq!(entries[0].scope, ScheduleScope::Agent);
    assert_eq!(entries[1].scope, ScheduleScope::Worktree);
    assert_eq!(entries[2].scope, ScheduleScope::Worktree);
}

#[core::prelude::v1::test]
fn pane_runs_matches_pane_and_pr_pane_and_excludes_composer_run() {
    let mk_run = |id, script: &str, state, input| RunSummary {
        id,
        script: script.into(),
        name: script.into(),
        trigger: 0,
        trigger_name: None,
        reason: Reason::Manual,
        scheduled: None,
        started_at: 1_000,
        finished_at: (state != RunState::Running).then_some(1_050),
        state,
        detail: None,
        steps: 3,
        current_step: (state == RunState::Running).then_some(2),
        agents: 1,
        tokens: None,
        input,
        hook: None,
    };
    let status = status_with(
        Vec::new(),
        vec![
            mk_run(
                10,
                "pr-gate",
                RunState::Running,
                Some(RunInput::pr_pane("pane-a")),
            ),
            mk_run(
                11,
                "pane-audit",
                RunState::Running,
                Some(RunInput::panes(["pane-a".into()])),
            ),
            mk_run(
                12,
                "other-pane",
                RunState::Running,
                Some(RunInput::panes(["pane-b".into()])),
            ),
        ],
    );
    let found = pane_runs_for_chat(&status, "pane-a", Some(10), &[]);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].id, 11);

    // Dismissed run IDs stay excluded.
    let found_dismissed = pane_runs_for_chat(&status, "pane-a", None, &[10, 11]);
    assert!(found_dismissed.is_empty());
}

#[core::prelude::v1::test]
fn pane_runs_prioritizes_older_running_job_over_newer_finished_jobs() {
    let mk_run = |id, script: &str, state| RunSummary {
        id,
        script: script.into(),
        name: script.into(),
        trigger: 0,
        trigger_name: None,
        reason: Reason::Manual,
        scheduled: None,
        started_at: 1_000 + id,
        finished_at: (state != RunState::Running).then_some(1_100 + id),
        state,
        detail: None,
        steps: 3,
        current_step: (state == RunState::Running).then_some(2),
        agents: 1,
        tokens: None,
        input: Some(RunInput::panes(["pane-a".into()])),
        hook: None,
    };
    // Status lists runs newest-ID first: three finished runs before one older running job.
    let status = status_with(
        Vec::new(),
        vec![
            mk_run(40, "done-3", RunState::Completed),
            mk_run(39, "done-2", RunState::Completed),
            mk_run(38, "done-1", RunState::Completed),
            mk_run(30, "still-running", RunState::Running),
        ],
    );
    let found = pane_runs_for_chat(&status, "pane-a", None, &[]);
    let ids: Vec<i64> = found.iter().map(|r| r.id).collect();
    assert_eq!(ids, [30, 40, 39]);
}
