//! Deliveries no script claims become nudges (`docs/webhooks-plan.md`):
//! which pull request, branch or commit changed, and what kind of change,
//! for the programs that read them on timers. The hooks thread adds them
//! here and the daemon takes those due on its tick, so a burst about one
//! commit is one refresh now and one after [`HOLD`].

use serde_json::Value;
use sheprd_chat_protocol::nudge::{Kind, Nudge, Target, by_greptile};
use std::{
    collections::{HashMap, VecDeque},
    sync::{Mutex, PoisonError},
};

/// Seconds between two equal nudges: as often as the fastest timer.
const HOLD: i64 = 20;
/// Nudges sent a minute, whatever they are about.
const PER_MINUTE: usize = 30;
/// Nudges waiting to be sent; past it a change waits for the timers.
const WAITING: usize = 64;

/// What the delivery `data` (`delivery_data`) of `event` asks to be read
/// again; nothing when it is about another repository than `expected`.
pub fn of(event: Option<&str>, data: &Value, expected: Option<&str>) -> Vec<Nudge> {
    let Some(body) = data.get("body") else {
        return Vec::new();
    };
    let text = |path: &str| body.pointer(path).and_then(Value::as_str);
    let Some(repo) = text("/repository/full_name")
        .filter(|repo| expected.is_none_or(|expected| expected.eq_ignore_ascii_case(repo)))
    else {
        return Vec::new();
    };
    let action = text("/action").unwrap_or_default();
    let pull = |path: &str| body.pointer(path).and_then(Value::as_u64).map(Target::Pull);
    let head = |path: &str| {
        (action == "completed")
            .then(|| text(path))
            .flatten()
            .map(|sha| Target::Head(sha.to_owned()))
    };
    // By the account GitHub signed for, never by what the text says.
    let written = |path: &str, kind| {
        let user = |field: &str| text(&format!("{path}/{field}"));
        if by_greptile(user("type"), user("login")) {
            Kind::Greptile
        } else {
            kind
        }
    };
    let mut found = Vec::new();
    match event.unwrap_or_default() {
        "pull_request" => {
            if matches!(
                action,
                "opened"
                    | "synchronize"
                    | "closed"
                    | "reopened"
                    | "ready_for_review"
                    | "converted_to_draft"
                    | "edited"
                    | "enqueued"
                    | "dequeued"
                    | "review_requested"
                    | "review_request_removed"
            ) {
                found.push((Kind::PullRequest, pull("/pull_request/number")));
            }
            // A checkout that had no pull request is known by its branch.
            if matches!(action, "opened" | "reopened")
                && !sheprd_automation::webhook::from_fork(data)
            {
                let branch = text("/pull_request/head/ref").map(str::to_owned);
                found.push((Kind::PullRequest, branch.map(Target::Branch)));
            }
        }
        "check_run" => found.push((Kind::Checks, head("/check_run/head_sha"))),
        "check_suite" => found.push((Kind::Checks, head("/check_suite/head_sha"))),
        "workflow_run" => found.push((Kind::Checks, head("/workflow_run/head_sha"))),
        "status" => {
            let ended = text("/state").is_some_and(|state| state != "pending");
            let sha = text("/sha").filter(|_| ended).map(str::to_owned);
            found.push((Kind::Checks, sha.map(Target::Head)));
        }
        "pull_request_review_thread" => {
            found.push((Kind::Review, pull("/pull_request/number")));
        }
        "pull_request_review" => found.push((
            written("/review/user", Kind::Review),
            pull("/pull_request/number"),
        )),
        "pull_request_review_comment" => found.push((
            written("/comment/user", Kind::Review),
            pull("/pull_request/number"),
        )),
        "issue_comment" if body.pointer("/issue/pull_request").is_some() => found.push((
            written("/comment/user", Kind::Comment),
            pull("/issue/number"),
        )),
        "push" => {
            let branch = text("/repository/default_branch").filter(|branch| {
                text("/ref").and_then(|name| name.strip_prefix("refs/heads/")) == Some(branch)
            });
            found.push((
                Kind::Base,
                branch.map(|name| Target::Branch(name.to_owned())),
            ));
        }
        _ => {}
    }
    found
        .into_iter()
        .filter_map(|(kind, target)| Nudge::new(repo, kind, target?))
        .collect()
}

/// Nudges between the hooks thread and the daemon.
#[derive(Debug, Default)]
pub struct Queue(Mutex<Inner>);

#[derive(Debug, Default)]
struct Inner {
    waiting: Vec<Nudge>,
    /// Those sent lately, and when.
    sent: HashMap<Nudge, i64>,
    /// When each of the last minute's was sent.
    minute: VecDeque<i64>,
}

impl Queue {
    pub fn push(&self, nudges: impl IntoIterator<Item = Nudge>) {
        let mut inner = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        for nudge in nudges {
            if inner.waiting.len() < WAITING && !inner.waiting.contains(&nudge) {
                inner.waiting.push(nudge);
            }
        }
    }

    /// The nudges to send at `now`, oldest first. The others stay.
    pub fn take_due(&self, now: i64) -> Vec<Nudge> {
        let mut inner = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        // A clock set back must not hold any for longer than it should.
        inner.sent.retain(|_, at| *at <= now && now - *at < HOLD);
        inner.minute.retain(|at| *at <= now && now - *at < 60);
        let mut due = Vec::new();
        for nudge in std::mem::take(&mut inner.waiting) {
            if inner.sent.contains_key(&nudge) || inner.minute.len() >= PER_MINUTE {
                inner.waiting.push(nudge);
                continue;
            }
            inner.sent.insert(nudge.clone(), now);
            inner.minute.push_back(now);
            due.push(nudge);
        }
        due
    }
}

#[cfg(test)]
#[path = "nudges_tests.rs"]
mod tests;
