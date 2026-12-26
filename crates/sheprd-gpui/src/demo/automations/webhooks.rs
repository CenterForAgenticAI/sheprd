//! The demo's webhooks: a script GitHub starts, one repository whose pull
//! requests follow its own webhook, and one still read on a timer. The
//! buttons change them in memory; GitHub is never asked.

use sheprd_automation::report::{
    DeliveryAbout, REPOSITORY_WEBHOOK, Reason, RepoConnection, RepoConnections, RepoWebhook,
    RepoWebhooks, RunHook, RunState, RunSummary, ScriptCaps, ScriptState, ScriptStatus,
    TriggerStatus, WebhookDelivery, WebhookOwner, WebhookStatus,
};

const API: &str = "acme/acme-api";
const WEB: &str = "acme/acme-web";
const TRIGGER: &str = "ci-failed";
/// GitHub's ids of the script's webhook here, and of the first repository's
/// own.
const SCRIPT_ID: u64 = 501;
const OWN_ID: u64 = 510;

/// The run the newest delivery started.
pub(super) fn run(repo: &str, now: i64) -> RunSummary {
    RunSummary {
        id: 42,
        script: format!("{repo}/.sheprd/automations/fix-ci.luau"),
        name: "fix-ci".to_owned(),
        trigger: 0,
        trigger_name: Some(TRIGGER.to_owned()),
        reason: Reason::Webhook,
        scheduled: None,
        started_at: now - 420,
        finished_at: Some(now - 220),
        state: RunState::Completed,
        // i18n: data
        detail: Some("Fixed the failing auth test and pushed".to_owned()),
        steps: 2,
        current_step: None,
        agents: 1,
        tokens: Some(31_500),
        input: None,
        hook: Some(Box::new(RunHook {
            event: "workflow_run".to_owned(),
            delivery: "demo-delivery-1".to_owned(),
            repo: API.to_owned(),
            action: "failure".to_owned(),
            branch: "main".to_owned(),
            ..RunHook::default()
        })),
    }
}

/// The script it belongs to.
pub(super) fn script(repo: &str, run: &RunSummary) -> ScriptStatus {
    ScriptStatus {
        path: run.script.clone(),
        name: run.name.clone(),
        repo: Some(repo.to_owned()),
        hash: "demo-hash-fix-ci".to_owned(),
        state: ScriptState::Active,
        reason: None,
        caps: Some(ScriptCaps {
            agents_per_run: 1,
            tokens_per_day: 200_000,
            wall_time_seconds: 1_800,
        }),
        triggers: vec![TriggerStatus {
            index: 0,
            name: Some(TRIGGER.to_owned()),
            title: Some("Fix CI when main fails".to_owned()), // i18n: data
            // i18n: data
            schedule: "on a webhook GitHub signed for acme/acme-api, events workflow_run"
                .to_owned(),
            zone: "UTC".to_owned(),
            next: None,
            for_each: None,
            batch: false,
        }],
        plan: Some(
            // i18n: data
            "1. pull main\n2. agent claude: fix the failing workflow run".to_owned(),
        ),
        last_run: Some(run.clone()),
        running: None,
        tokens_today: Some(31_500),
    }
}

/// The webhooks this computer takes.
pub(super) fn taken(run: &RunSummary, now: i64) -> Vec<WebhookStatus> {
    let came = |ago: i64, outcome: &str, about: DeliveryAbout| WebhookDelivery {
        at: now - ago,
        event: "workflow_run".to_owned(),
        about,
        status: 200,
        outcome: outcome.to_owned(),
        ..WebhookDelivery::default()
    };
    let about = |action: &str, branch: &str| DeliveryAbout {
        action: action.to_owned(),
        branch: branch.to_owned(),
        ..DeliveryAbout::default()
    };
    let missed = |path: &str, found: &str, about: DeliveryAbout| DeliveryAbout {
        missed: Some(path.to_owned()),
        found: Some(found.to_owned()),
        ..about
    };
    vec![
        WebhookStatus {
            script: Some(run.script.clone()),
            trigger: TRIGGER.to_owned(),
            repo: Some(API.to_owned()),
            last_delivery: Some(now - 421),
            deliveries: vec![
                WebhookDelivery {
                    run: Some(run.id),
                    ..came(421, "fired", about("failure", "main"))
                },
                came(
                    1_900,
                    "filtered",
                    missed(
                        "body.workflow_run.head_branch",
                        "fix/tabs",
                        about("failure", "fix/tabs"),
                    ),
                ),
                came(
                    4_100,
                    "filtered",
                    missed(
                        "body.workflow_run.conclusion",
                        "success",
                        about("success", "main"),
                    ),
                ),
            ],
            ..WebhookStatus::default()
        },
        own(API, Some(now - 75)),
    ]
}

/// A repository's own webhook, which only refreshes its pull requests.
fn own(repo: &str, last_delivery: Option<i64>) -> WebhookStatus {
    WebhookStatus {
        repo: Some(repo.to_owned()),
        last_delivery,
        ..WebhookStatus::default()
    }
}

/// GitHub's id for a repository's own webhook here.
fn own_id(repo: &str) -> u64 {
    OWN_ID + u64::from(repo != API)
}

fn is_own(hook: &WebhookStatus, repo: &str) -> bool {
    hook.script.is_none() && hook.repo.as_deref() == Some(repo)
}

/// `hooks github status`.
pub(super) fn status(hooks: &[WebhookStatus]) -> RepoConnections {
    RepoConnections {
        repositories: hooks
            .iter()
            .filter(|hook| hook.script.is_none())
            .filter_map(|hook| {
                let repo = hook.repo.clone()?;
                let state = match hook.last_delivery {
                    Some(_) => "connected",
                    None => "waiting",
                };
                Some(RepoConnection {
                    state: state.to_owned(),
                    id: own_id(&repo),
                    last_delivery_at: hook.last_delivery,
                    last_event: hook.last_delivery.map(|_| "pull_request".to_owned()),
                    repo,
                })
            })
            .collect(),
        not_connected: [API, WEB]
            .into_iter()
            .filter(|repo| !hooks.iter().any(|hook| is_own(hook, repo)))
            .map(str::to_owned)
            .collect(),
    }
}

/// `hooks github list --repo REPO`.
pub(super) fn list(hooks: &[WebhookStatus], repo: &str) -> RepoWebhooks {
    let mut found: Vec<RepoWebhook> = hooks
        .iter()
        .filter(|hook| hook.repo.as_deref() == Some(repo))
        .map(|hook| RepoWebhook {
            id: match hook.script {
                Some(_) => SCRIPT_ID,
                None => own_id(repo),
            },
            owner: WebhookOwner::ThisComputer,
            trigger: Some(match hook.script {
                Some(_) => hook.trigger.clone(),
                None => REPOSITORY_WEBHOOK.to_owned(),
            }),
            host: "hooks.example.org".to_owned(),
            active: true,
            ..RepoWebhook::default()
        })
        .collect();
    if repo == API {
        found.push(RepoWebhook {
            id: 520,
            owner: WebhookOwner::Fleet,
            computer: Some("studio".to_owned()),
            connected: Some(true),
            host: "studio.example.org".to_owned(),
            active: true,
            ..RepoWebhook::default()
        });
        found.push(RepoWebhook {
            id: 521,
            host: "hooks.slack.com".to_owned(),
            active: true,
            ..RepoWebhook::default()
        });
    }
    RepoWebhooks {
        repo: repo.to_owned(),
        hooks: found,
        fleet_known: true,
        ..RepoWebhooks::default()
    }
}

/// `hooks show`: made-up values, so the copy buttons have something to copy.
pub(super) fn show() -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "url": format!("https://hooks.example.org/h/{}", "demo".repeat(11).get(1..).unwrap_or_default()),
        "secret": "demo-secret-".repeat(4).get(5..).unwrap_or_default(),
    }))
    .unwrap_or_default()
}

/// `hooks github add` without `--yes`: what it would connect.
pub(super) fn adding() -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "ok": true,
        "message": "",
        "repo": API,
        "events": ["workflow_run"],
    }))
    .unwrap_or_default()
}

/// What `hooks github add`, `connect` and `remove` change.
pub(super) fn change(hooks: &mut Vec<WebhookStatus>, args: &[&str]) {
    match args {
        ["connect", "--repo", repo, ..] if !hooks.iter().any(|hook| is_own(hook, repo)) => {
            hooks.push(own(repo, None));
        }
        ["remove", "--repo", repo, id, ..] => {
            let id: u64 = id.parse().unwrap_or_default();
            if id == own_id(repo) {
                hooks.retain(|hook| !is_own(hook, repo));
            } else if id == SCRIPT_ID {
                for hook in hooks.iter_mut().filter(|hook| hook.script.is_some()) {
                    hook.repo = None;
                }
            }
        }
        ["add" | "remove", script, ..] => {
            let to = (args[0] == "add").then(|| API.to_owned());
            for hook in hooks
                .iter_mut()
                .filter(|hook| hook.script.as_deref() == Some(*script))
            {
                hook.repo.clone_from(&to);
            }
        }
        _ => {}
    }
}
