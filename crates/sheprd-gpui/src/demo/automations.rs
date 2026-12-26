//! In-process demo automation reports and mutations, answering
//! `automations/fetch.rs` without spawning `sheprd-automate` or touching real
//! schedules. Mutations update in-memory state and record to the demo journal.

mod webhooks;

use sheprd_automation::report::{
    Daemon, Done, HostCaps, LogText, PROTOCOL, Reason, RunDetail, RunState, RunSummary, ScriptCaps,
    ScriptState, ScriptStatus, Status, StepRecord, StepState, Terminals, Tokens, TriggerStatus,
    Usage, WebhookStatus,
};
use std::{
    sync::{Mutex, OnceLock, PoisonError},
    time::{SystemTime, UNIX_EPOCH},
};

struct State {
    paused_all: bool,
    running: bool,
    scripts: Vec<ScriptStatus>,
    runs: Vec<RunSummary>,
    next_run_id: i64,
    webhooks: Vec<WebhookStatus>,
}

static STATE: OnceLock<Mutex<State>> = OnceLock::new();

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

fn state() -> std::sync::MutexGuard<'static, State> {
    STATE
        .get_or_init(|| Mutex::new(initial_state()))
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

fn initial_state() -> State {
    let now = now_secs();
    let repo_api = super::current()
        .map(|p| p.projects().join("demo-studio").join("acme-api"))
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "/demo/acme-api".to_owned());
    let repo_web = super::current()
        .map(|p| p.projects().join("demo-studio").join("acme-web"))
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "/demo/acme-web".to_owned());

    let run1 = RunSummary {
        id: 41,
        script: format!("{repo_api}/.sheprd/automations/nightly-triage.luau"),
        name: "nightly-triage".to_owned(),
        trigger: 0,
        trigger_name: Some("nightly".to_owned()),
        reason: Reason::Schedule,
        scheduled: Some(now - 3600 * 5),
        started_at: now - 3600 * 5 + 4,
        finished_at: Some(now - 3600 * 5 + 148),
        state: RunState::Completed,
        // i18n: data
        detail: Some("Triaged 3 failing CI checks and opened 1 draft fix".to_owned()),
        steps: 3,
        current_step: None,
        agents: 1,
        tokens: Some(48_200),
        input: None,
        hook: None,
    };
    let run2 = RunSummary {
        id: 40,
        script: format!("{repo_web}/.sheprd/automations/release-notes.luau"),
        name: "release-notes".to_owned(),
        trigger: 0,
        trigger_name: Some("weekly".to_owned()),
        reason: Reason::Manual,
        scheduled: None,
        started_at: now - 3600 * 18,
        finished_at: Some(now - 3600 * 18 + 92),
        state: RunState::Completed,
        // i18n: data
        detail: Some("Drafted release highlights from 14 merged PRs".to_owned()),
        steps: 2,
        current_step: None,
        agents: 1,
        tokens: Some(29_400),
        input: None,
        hook: None,
    };

    let hooked = webhooks::run(&repo_api, now);

    let scripts = vec![
        webhooks::script(&repo_api, &hooked),
        ScriptStatus {
            path: run1.script.clone(),
            name: "nightly-triage".to_owned(),
            repo: Some(repo_api.clone()),
            hash: "demo-hash-nightly-triage".to_owned(),
            state: ScriptState::Active,
            reason: None,
            caps: Some(ScriptCaps {
                agents_per_run: 1,
                tokens_per_day: 250_000,
                wall_time_seconds: 900,
            }),
            triggers: vec![TriggerStatus {
                index: 0,
                name: Some("nightly".to_owned()),
                title: Some("Nightly CI triage".to_owned()), // i18n: data
                schedule: "daily at 03:00".to_owned(),       // i18n: data
                zone: "UTC".to_owned(),
                next: Some(now + 3600 * 11),
                for_each: None,
                batch: false,
            }],
            plan: Some(
                // i18n: data
                "1. pull main\n2. check failed CI runs\n3. agent claude: summarize & draft fix"
                    .to_owned(),
            ),
            last_run: Some(run1.clone()),
            running: None,
            tokens_today: Some(48_200),
        },
        ScriptStatus {
            path: format!("{repo_api}/.sheprd/automations/dependency-audit.luau"),
            name: "dependency-audit".to_owned(),
            repo: Some(repo_api),
            hash: "demo-hash-dep-audit".to_owned(),
            state: ScriptState::AwaitingApproval,
            // i18n: data
            reason: Some("New automation waiting for approval".to_owned()),
            caps: Some(ScriptCaps {
                agents_per_run: 1,
                tokens_per_day: 150_000,
                wall_time_seconds: 600,
            }),
            triggers: vec![TriggerStatus {
                index: 0,
                name: Some("monday".to_owned()),
                title: Some("Weekly dependency audit".to_owned()), // i18n: data
                schedule: "weekly Mon 09:00".to_owned(),           // i18n: data
                zone: "UTC".to_owned(),
                next: None,
                for_each: None,
                batch: false,
            }],
            // i18n: data
            plan: Some("1. read Dependabot alerts\n2. agent codex: open patch PRs".to_owned()),
            last_run: None,
            running: None,
            tokens_today: None,
        },
        ScriptStatus {
            path: run2.script.clone(),
            name: "release-notes".to_owned(),
            repo: Some(repo_web),
            hash: "demo-hash-release-notes".to_owned(),
            state: ScriptState::Paused,
            // i18n: data
            reason: Some("Paused during demo walkthrough".to_owned()),
            caps: Some(ScriptCaps {
                agents_per_run: 1,
                tokens_per_day: 100_000,
                wall_time_seconds: 300,
            }),
            triggers: vec![TriggerStatus {
                index: 0,
                name: Some("weekly".to_owned()),
                title: Some("Draft release notes".to_owned()), // i18n: data
                schedule: "manual only".to_owned(),            // i18n: data
                zone: "UTC".to_owned(),
                next: None,
                for_each: None,
                batch: false,
            }],
            // i18n: data
            plan: Some("1. collect merged PRs\n2. agent claude: draft changelog".to_owned()),
            last_run: Some(run2.clone()),
            running: None,
            tokens_today: Some(29_400),
        },
    ];

    State {
        paused_all: false,
        running: true,
        scripts,
        webhooks: webhooks::taken(&hooked, now),
        runs: vec![hooked, run1, run2],
        next_run_id: 43,
    }
}

/// Answers one `herdr-automate` CLI invocation in demo mode, returning raw
/// stdout bytes as the CLI would print them.
pub(crate) fn run(args: &[&str]) -> Vec<u8> {
    let trimmed: Vec<&str> = args
        .iter()
        .copied()
        .filter(|arg| *arg != "--json")
        .collect();
    match trimmed.as_slice() {
        ["--version"] => format!("herdr-automate {}\n", crate::APP_VERSION).into_bytes(),
        ["status"] => {
            let st = state();
            let now = now_secs();
            let repos: Vec<String> = st.scripts.iter().filter_map(|s| s.repo.clone()).collect();
            let status = Status {
                webhook_chats: Vec::new(),
                receiving: true,
                protocol: PROTOCOL,
                version: crate::APP_VERSION.to_owned(),
                daemon: Daemon {
                    running: st.running,
                    pid: Some(std::process::id()),
                    version: Some(crate::APP_VERSION.to_owned()),
                    started_at: Some(now - 3600),
                    beat_at: Some(now),
                    paused_all: st.paused_all,
                    service: true,
                },
                caps: HostCaps::default(),
                today: Tokens {
                    input: 64_100,
                    output: 13_500,
                    cache_read: 42_000,
                    cache_write: 4_800,
                },
                repos,
                connected: Vec::new(),
                webhooks: st.webhooks.clone(),
                scripts: st.scripts.clone(),
                runs: st.runs.clone(),
            };
            serde_json::to_vec(&status).unwrap_or_default()
        }
        ["hooks", "github", "status"] => {
            serde_json::to_vec(&webhooks::status(&state().webhooks)).unwrap_or_default()
        }
        ["hooks", "github", "list", "--repo", repo] => {
            serde_json::to_vec(&webhooks::list(&state().webhooks, repo)).unwrap_or_default()
        }
        ["hooks", "github", "add", rest @ ..] if !rest.contains(&"--yes") => webhooks::adding(),
        ["hooks", "show", ..] => webhooks::show(),
        ["runs", "show", id] => {
            let id: i64 = id.parse().unwrap_or(41);
            let st = state();
            let run = st
                .runs
                .iter()
                .find(|r| r.id == id)
                .cloned()
                .or_else(|| st.runs.first().cloned())
                .unwrap_or_else(|| RunSummary {
                    id,
                    script: "demo".to_owned(),
                    name: "demo".to_owned(),
                    trigger: 0,
                    trigger_name: None,
                    reason: Reason::Manual,
                    scheduled: None,
                    started_at: now_secs() - 60,
                    finished_at: Some(now_secs() - 10),
                    state: RunState::Completed,
                    detail: None,
                    steps: 1,
                    current_step: None,
                    agents: 1,
                    tokens: Some(12_000),
                    input: None,
                    hook: None,
                });
            let detail = RunDetail {
                steps: vec![
                    StepRecord {
                        position: 1,
                        kind: "pull".to_owned(),
                        summary: "Pull main".to_owned(), // i18n: data
                        started_at: run.started_at,
                        finished_at: Some(run.started_at + 4),
                        state: StepState::Succeeded,
                        exit: Some(0),
                        log_tail: "Already up to date.\n".to_owned(), // i18n: data
                        worktree: None,
                        pane: None,
                        terminals: Terminals::HerdrCore,
                        usage: Usage::default(),
                    },
                    StepRecord {
                        position: 2,
                        kind: "agent".to_owned(),
                        // i18n: data
                        summary: "Analyze failures and summarize findings".to_owned(),
                        started_at: run.started_at + 4,
                        finished_at: run.finished_at,
                        state: StepState::Succeeded,
                        exit: Some(0),
                        // i18n: data
                        log_tail: "Found 1 flaky integration test; drafted summary.\n".to_owned(),
                        worktree: None,
                        pane: None,
                        terminals: Terminals::HerdrCore,
                        usage: Usage {
                            tokens: Some(Tokens {
                                input: 36_000,
                                output: 6_200,
                                cache_read: 6_000,
                                cache_write: 0,
                            }),
                            cpu_ms: Some(1_840),
                            peak_memory: Some(128 * 1024 * 1024),
                        },
                    },
                ],
                run,
            };
            serde_json::to_vec(&detail).unwrap_or_default()
        }
        ["runs", script] => {
            let st = state();
            let list: Vec<RunSummary> = st
                .runs
                .iter()
                .filter(|r| r.script == *script || r.name == *script)
                .cloned()
                .collect();
            serde_json::to_vec(&list).unwrap_or_default()
        }
        ["log", "--daemon", ..] => {
            let log = LogText {
                // i18n: data
                text: "demo automation daemon ready (in-process, no background process)\n"
                    .to_owned(),
                truncated: false,
            };
            serde_json::to_vec(&log).unwrap_or_default()
        }
        ["log", run_id, ..] => {
            let log = LogText {
                text: format!(
                    // i18n: data
                    "[demo run #{run_id}] step 1: pull main -> ok\n\
                     [demo run #{run_id}] step 2: agent triage -> completed (no real commands run)\n"
                ),
                truncated: false,
            };
            serde_json::to_vec(&log).unwrap_or_default()
        }
        other => handle_mutation(other),
    }
}

fn handle_mutation(args: &[&str]) -> Vec<u8> {
    let mut st = state();
    let command = args.join(" ");
    let mut created_run = None;
    match args {
        ["install-sample", sample_id, rest @ ..] => {
            let repo = rest
                .windows(2)
                .find_map(|pair| (pair[0] == "--repo").then_some(pair[1]))
                .map(str::to_owned)
                .or_else(|| st.scripts.first().and_then(|s| s.repo.clone()))
                .unwrap_or_else(|| "/demo/acme-api".to_owned());
            let sample = sheprd_automation::samples::ALL
                .iter()
                .find(|s| s.id == *sample_id);
            let filename = sample
                .map(|s| s.filename.to_owned())
                .unwrap_or_else(|| format!("{sample_id}.luau"));
            let path = format!("{repo}/.herdr/automations/{filename}");
            let already = st.scripts.iter().any(|s| s.path == path);
            if !already {
                let title = sample.map(|s| s.name).unwrap_or(sample_id);
                let schedule = sample
                    .map(|s| s.schedule.to_owned())
                    // i18n: data
                    .unwrap_or_else(|| "manual only".to_owned());
                let plan = sample.map(|s| s.summary.to_owned());
                st.scripts.push(ScriptStatus {
                    path,
                    name: (*sample_id).to_owned(),
                    repo: Some(repo),
                    hash: format!("demo-sample-{sample_id}"),
                    state: ScriptState::AwaitingApproval,
                    // i18n: data
                    reason: Some("Installed sample waiting for approval".to_owned()),
                    caps: Some(ScriptCaps {
                        agents_per_run: 1,
                        tokens_per_day: 150_000,
                        wall_time_seconds: 600,
                    }),
                    triggers: vec![TriggerStatus {
                        index: 0,
                        name: Some((*sample_id).to_owned()),
                        title: Some(title.to_owned()),
                        schedule,
                        zone: "UTC".to_owned(),
                        next: None,
                        for_each: None,
                        batch: false,
                    }],
                    plan,
                    last_run: None,
                    running: None,
                    tokens_today: None,
                });
            }
        }
        ["approve", target, ..] => {
            if let Some(script) = st
                .scripts
                .iter_mut()
                .find(|s| s.path == *target || s.name == *target)
            {
                script.state = ScriptState::Active;
                script.reason = None;
            }
        }
        ["pause", "--all", ..] => st.paused_all = true,
        ["resume", "--all", ..] => st.paused_all = false,
        ["pause", target, ..] => {
            if let Some(script) = st
                .scripts
                .iter_mut()
                .find(|s| s.path == *target || s.name == *target)
            {
                script.state = ScriptState::Paused;
            }
        }
        ["resume", target, ..] => {
            if let Some(script) = st
                .scripts
                .iter_mut()
                .find(|s| s.path == *target || s.name == *target)
            {
                script.state = ScriptState::Active;
                script.reason = None;
            }
        }
        ["hooks", "github", change @ ..] => webhooks::change(&mut st.webhooks, change),
        ["start", ..] => st.running = true,
        ["stop" | "shutdown", ..] => st.running = false,
        ["run-now", target, ..] => {
            let id = st.next_run_id;
            st.next_run_id += 1;
            let now = now_secs();
            let name = st
                .scripts
                .iter()
                .find(|s| s.path == *target || s.name == *target)
                .map(|s| s.name.clone())
                .unwrap_or_else(|| (*target).to_owned());
            let summary = RunSummary {
                id,
                script: (*target).to_owned(),
                name,
                trigger: 0,
                trigger_name: Some("manual".to_owned()),
                reason: Reason::Manual,
                scheduled: None,
                started_at: now,
                finished_at: Some(now + 1),
                state: RunState::Completed,
                detail: Some("Demo run recorded in journal".to_owned()), // i18n: data
                steps: 1,
                current_step: None,
                agents: 1,
                tokens: Some(4_200),
                input: None,
                hook: None,
            };
            if let Some(script) = st
                .scripts
                .iter_mut()
                .find(|s| s.path == *target || s.name == *target)
            {
                script.last_run = Some(summary.clone());
            }
            st.runs.insert(0, summary);
            created_run = Some(id);
        }
        _ => {}
    }
    drop(st);
    super::record(
        sheprd_demo::Effect::AutomationAction,
        // i18n: data
        format!("Would have run automation command: {command}"),
    );
    let done = Done {
        ok: true,
        // i18n: data
        message: format!("Demo recorded: {command}"),
        run: created_run,
    };
    serde_json::to_vec(&done).unwrap_or_default()
}
