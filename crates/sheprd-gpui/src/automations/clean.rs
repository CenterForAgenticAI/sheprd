//! Every string a host's daemon reports, made safe to draw once, when it is
//! read: control and direction-override characters removed, and each field
//! cut to a bound that fits what it holds. A plan and a step's output keep
//! their line breaks. A plan longer than its bound is dropped rather than
//! cut, since approving shows the whole plan the hash covers or nothing.

use crate::notifications::unsafe_char;
use sheprd_automation::report::{
    DeliveryAbout, ItemRef, RunDetail, RunHook, RunInput, RunSummary, ScriptStatus, Status,
    StepRecord, TriggerStatus, WebhookDelivery, WebhookStatus,
};

/// A name: a script's, a trigger's, a step kind.
const NAME: usize = 256;
/// A file path or a repository.
const PATH: usize = 4096;
/// A reason, a failure's detail, a step's summary.
const REASON: usize = 2000;
/// A version, a time zone, a pane ID.
const SHORT: usize = 128;
/// The longest plan kept; the daemon's are a few to tens of KiB.
pub(crate) const PLAN: usize = 256 * 1024;
/// The end of a step's output kept.
const TAIL: usize = 64 * 1024;

/// One line of text: no control characters, at most `limit` characters.
pub(crate) fn line(text: &str, limit: usize) -> String {
    crate::notifications::safe_text(text, limit)
}

/// Several lines: line breaks kept, other control characters removed, the
/// first `limit` characters.
pub(crate) fn lines(text: &str, limit: usize) -> String {
    text.chars()
        .filter(|c| *c == '\n' || *c == '\t' || !unsafe_char(*c))
        .take(limit)
        .collect()
}

/// [`lines`], keeping the last `limit` characters: the end of an output.
pub(crate) fn tail(text: &str, limit: usize) -> String {
    let kept: Vec<char> = text
        .chars()
        .filter(|c| *c == '\n' || *c == '\t' || !unsafe_char(*c))
        .collect();
    kept[kept.len().saturating_sub(limit)..].iter().collect()
}

fn opt(text: Option<String>, limit: usize) -> Option<String> {
    text.map(|text| line(&text, limit))
}

/// A plan, whole or not at all.
pub(crate) fn plan(plan: Option<String>) -> Option<String> {
    plan.filter(|plan| plan.chars().count() <= PLAN)
        .map(|plan| lines(&plan, PLAN))
}

pub(crate) fn status(status: Status) -> Status {
    let mut daemon = status.daemon;
    daemon.version = opt(daemon.version, SHORT);
    Status {
        version: line(&status.version, SHORT),
        daemon,
        repos: status
            .repos
            .into_iter()
            .map(|repo| line(&repo, PATH))
            .collect(),
        scripts: status.scripts.into_iter().map(script).collect(),
        runs: status.runs.into_iter().map(run).collect(),
        webhook_chats: status.webhook_chats.into_iter().map(run).collect(),
        webhooks: status.webhooks.into_iter().map(webhook).collect(),
        ..status
    }
}

fn script(script: ScriptStatus) -> ScriptStatus {
    ScriptStatus {
        path: line(&script.path, PATH),
        name: line(&script.name, NAME),
        repo: opt(script.repo, PATH),
        hash: line(&script.hash, SHORT),
        reason: opt(script.reason, REASON),
        triggers: script.triggers.into_iter().map(trigger).collect(),
        plan: plan(script.plan),
        last_run: script.last_run.map(run),
        ..script
    }
}

fn trigger(trigger: TriggerStatus) -> TriggerStatus {
    TriggerStatus {
        name: opt(trigger.name, NAME),
        title: opt(trigger.title, NAME),
        schedule: line(&trigger.schedule, NAME),
        zone: line(&trigger.zone, SHORT),
        ..trigger
    }
}

fn run(run: RunSummary) -> RunSummary {
    RunSummary {
        script: line(&run.script, PATH),
        name: line(&run.name, NAME),
        trigger_name: opt(run.trigger_name, NAME),
        detail: opt(run.detail, REASON),
        input: run.input.map(input),
        hook: run.hook.map(|hook| Box::new(started_for(*hook))),
        ..run
    }
}

/// A webhook, whose deliveries hold what a stranger may have written.
fn webhook(hook: WebhookStatus) -> WebhookStatus {
    WebhookStatus {
        script: opt(hook.script, PATH),
        trigger: line(&hook.trigger, NAME),
        repo: opt(hook.repo, NAME),
        deliveries: hook.deliveries.into_iter().map(delivery).collect(),
        ..hook
    }
}

fn delivery(delivery: WebhookDelivery) -> WebhookDelivery {
    let about = delivery.about;
    WebhookDelivery {
        event: line(&delivery.event, SHORT),
        about: DeliveryAbout {
            action: line(&about.action, SHORT),
            branch: line(&about.branch, SHORT),
            missed: opt(about.missed, NAME),
            found: opt(about.found, SHORT),
        },
        outcome: line(&delivery.outcome, SHORT),
        ..delivery
    }
}

fn started_for(hook: RunHook) -> RunHook {
    RunHook {
        event: line(&hook.event, SHORT),
        delivery: line(&hook.delivery, SHORT),
        repo: line(&hook.repo, NAME),
        action: line(&hook.action, SHORT),
        branch: line(&hook.branch, SHORT),
        panes: hook.panes.iter().map(|pane| line(pane, SHORT)).collect(),
        late: hook.late,
    }
}

/// What a run was started for: each item's fields cut short.
fn input(input: RunInput) -> RunInput {
    RunInput {
        kind: input.kind,
        commit: input.commit,
        // A display report needs the selected item, not the private queue guard.
        confirmed: None,
        items: input
            .items
            .into_iter()
            .map(|item| match item {
                ItemRef::Space { id, path, name } => ItemRef::Space {
                    id: opt(id, SHORT),
                    path: opt(path, PATH),
                    name: opt(name, NAME),
                },
                ItemRef::Pane { id } => ItemRef::Pane {
                    id: line(&id, SHORT),
                },
                ItemRef::Pr { repo, number, pane } => ItemRef::Pr {
                    repo: opt(repo, PATH),
                    number,
                    pane: opt(pane, SHORT),
                },
                ItemRef::Issue { repo, number } => ItemRef::Issue {
                    repo: opt(repo, PATH),
                    number,
                },
                ItemRef::Repo { path } => ItemRef::Repo {
                    path: line(&path, PATH),
                },
                ItemRef::File { path } => ItemRef::File {
                    path: line(&path, PATH),
                },
            })
            .collect(),
    }
}

/// `runs SCRIPT --json`: each run made safe as a status's are.
pub(crate) fn runs(runs: Vec<RunSummary>) -> Vec<RunSummary> {
    runs.into_iter().map(run).collect()
}

pub(crate) fn detail(detail: RunDetail) -> RunDetail {
    RunDetail {
        run: run(detail.run),
        steps: detail.steps.into_iter().map(step).collect(),
    }
}

fn step(step: StepRecord) -> StepRecord {
    StepRecord {
        kind: line(&step.kind, NAME),
        summary: line(&step.summary, REASON),
        log_tail: tail(&step.log_tail, TAIL),
        worktree: opt(step.worktree, PATH),
        pane: opt(step.pane, SHORT),
        ..step
    }
}
