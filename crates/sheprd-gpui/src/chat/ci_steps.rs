//! The steps of the failed and running GitHub Actions jobs a chat rail's
//! pull requests show, so a check says which step it stopped on. Read in the
//! background from a window tick, never from render, for on-screen chats
//! only: a finished job once, a running one at most every
//! [`RUNNING_EVERY`], with few reads in flight and a bounded cache.

use crate::{
    SheprdWindow,
    pull_request::{CheckDetail, Outcome, PullRequest},
};
use gpui::Context;
use sheprd_github::{
    actions_job::{self, Job},
    pr_actions::Target,
};
use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;

/// How often a running job's steps are read again.
const RUNNING_EVERY: Duration = Duration::from_secs(20);
/// How long an unreadable job waits before it is tried again.
const RETRY: Duration = Duration::from_secs(120);
/// Jobs whose steps are kept; the oldest read goes first.
const MAX_JOBS: usize = 256;
/// Reads at once, across every chat.
const MAX_IN_FLIGHT: usize = 4;
/// Failed and running checks a pull request lists; the rest are counted.
pub(crate) const SHOWN_CHECKS: usize = 8;

/// What is known of the jobs' steps.
#[derive(Default)]
pub(crate) struct CiSteps {
    jobs: HashMap<u64, Entry>,
    in_flight: HashSet<u64>,
}

struct Entry {
    /// The check's outcome when its steps were read: a running job that has
    /// finished since is read once more.
    outcome: Outcome,
    read: Instant,
    /// `None` while no read succeeded.
    job: Option<Job>,
}

/// What a check's row can show of its steps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Steps<'a> {
    Loading,
    Unavailable,
    Loaded(&'a Job),
}

impl CiSteps {
    pub(crate) fn steps(&self, job: u64) -> Steps<'_> {
        match self.jobs.get(&job) {
            Some(Entry { job: Some(job), .. }) => Steps::Loaded(job),
            Some(_) if !self.in_flight.contains(&job) => Steps::Unavailable,
            _ => Steps::Loading,
        }
    }

    /// Whether job `job`, whose check is `outcome`, should be read now.
    fn due(&self, job: u64, outcome: Outcome, now: Instant) -> bool {
        if self.in_flight.contains(&job) || self.in_flight.len() >= MAX_IN_FLIGHT {
            return false;
        }
        let Some(entry) = self.jobs.get(&job) else {
            return true;
        };
        let age = now.saturating_duration_since(entry.read);
        if entry.job.is_none() {
            return age >= RETRY;
        }
        entry.outcome != outcome || (outcome == Outcome::Pending && age >= RUNNING_EVERY)
    }

    fn start(&mut self, job: u64) {
        self.in_flight.insert(job);
    }

    /// Keeps what a read of `job` found. A failed read keeps the steps an
    /// earlier read found, so a running job does not blink out.
    fn finish(
        &mut self,
        job: u64,
        outcome: Outcome,
        result: sheprd_github::Result<Job>,
        now: Instant,
    ) {
        self.in_flight.remove(&job);
        let found = match result {
            Ok(found) => Some(found),
            Err(error) => {
                tracing::debug!(%error, job, "Cannot read a check's steps");
                None
            }
        };
        if !self.jobs.contains_key(&job) && self.jobs.len() >= MAX_JOBS {
            let oldest = self
                .jobs
                .iter()
                .min_by_key(|(_, entry)| entry.read)
                .map(|(job, _)| *job);
            if let Some(oldest) = oldest {
                self.jobs.remove(&oldest);
            }
        }
        let entry = self.jobs.entry(job).or_insert(Entry {
            outcome,
            read: now,
            job: None,
        });
        entry.read = now;
        if found.is_some() || entry.outcome != outcome {
            entry.job = found;
        }
        entry.outcome = outcome;
    }
}

/// Steps for the jobs of [`crate::pull_request::ci_fixture`]: the Windows
/// job stopped on its tests, the gate on its check, Android still building.
#[cfg(any(test, all(feature = "mockup", feature = "integration-test")))]
pub(crate) fn seed_fixture(steps: &mut CiSteps) {
    use chrono::{Duration as Span, Utc};
    use sheprd_github::actions_job::{Step, StepState};
    let now = Utc::now();
    let job = |list: &[(&str, StepState, i64)]| {
        let mut at = now - Span::minutes(70);
        Job {
            steps: list
                .iter()
                .enumerate()
                .map(|(index, (name, state, seconds))| {
                    let started = at;
                    at += Span::seconds(*seconds);
                    let ran = !matches!(state, StepState::Queued | StepState::Skipped);
                    Step {
                        number: index as u64 + 1,
                        name: (*name).to_owned(),
                        state: *state,
                        started: ran.then_some(started),
                        completed: (ran && *state != StepState::Running).then_some(at),
                    }
                })
                .collect(),
        }
    };
    let windows = job(&[
        ("Set up job", StepState::Passed, 2),              // i18n: data
        ("Checkout", StepState::Passed, 11),               // i18n: data
        ("Install Rust toolchain", StepState::Passed, 48), // i18n: data
        ("Restore cargo cache", StepState::Passed, 62),    // i18n: data
        ("Run cargo nextest", StepState::Cancelled, 3600), // i18n: data
        ("Upload test report", StepState::Skipped, 0),     // i18n: data
    ]);
    let gate = job(&[
        ("Set up job", StepState::Passed, 1),       // i18n: data
        ("Require all jobs", StepState::Failed, 3), // i18n: data
    ]);
    let mut android = job(&[
        ("Set up job", StepState::Passed, 2),            // i18n: data
        ("Gradle assembleDebug", StepState::Running, 0), // i18n: data
        ("Instrumented tests", StepState::Queued, 0),    // i18n: data
    ]);
    if let Some(step) = android.steps.get_mut(1) {
        step.started = Some(now - Span::minutes(6));
    }
    let read = Instant::now();
    for (job, outcome, found) in [
        (102, Outcome::Failed, windows),
        (104, Outcome::Failed, gate),
        (105, Outcome::Pending, android),
    ] {
        steps.finish(job, outcome, Ok(found), read);
    }
}

/// The checks a pull request lists under it: the failed ones, then the
/// running ones, each in GitHub's order, at most [`SHOWN_CHECKS`].
pub(crate) fn shown_checks(pr: &PullRequest) -> Vec<CheckDetail<'_>> {
    let mut checks: Vec<_> = pr
        .check_details()
        .filter(|check| matches!(check.outcome, Outcome::Failed | Outcome::Pending))
        .collect();
    checks.sort_by_key(|check| check.outcome != Outcome::Failed);
    checks.truncate(SHOWN_CHECKS);
    checks
}

impl SheprdWindow {
    /// Starts reading the steps of the jobs `pane_id`'s rail shows that are
    /// due. Called from the tick for on-screen classic rails.
    pub(crate) fn poll_chat_ci_steps(&mut self, pane_id: &str, cx: &mut Context<Self>) {
        let Some(chat) = self.chats.pane(pane_id) else {
            return;
        };
        if !chat.rail {
            return;
        }
        let urls: Vec<String> = chat
            .session
            .transcript()
            .pull_requests
            .iter()
            .rev()
            .take(crate::chat::rail_pulls::CI_PULL_REQUESTS)
            .map(|pull| pull.url.clone())
            .collect();
        if urls.is_empty() {
            return;
        }
        let Some(tokens) = self.pr_tokens() else {
            return;
        };
        let now = Instant::now();
        let mut wanted = Vec::new();
        for url in urls {
            // The rail shows no CI for a merged or closed pull request.
            let Some(pr) = self
                .rail_pull_request(&url)
                .filter(|pr| pr.state == crate::pull_request::State::Open)
            else {
                continue;
            };
            let Ok(target) = Target::for_reading(&pr) else {
                continue;
            };
            let Some(token) = tokens.for_owner(&target.server, &target.owner) else {
                continue;
            };
            for check in shown_checks(&pr) {
                if let Some(job) = check.job {
                    wanted.push((
                        job,
                        check.outcome,
                        token.clone(),
                        target.owner.clone(),
                        target.repo.clone(),
                    ));
                }
            }
        }
        let mut reads = Vec::new();
        for read in wanted {
            if self.ci_steps.due(read.0, read.1, now) {
                self.ci_steps.start(read.0);
                reads.push(read);
            }
        }
        for (job, outcome, token, owner, repo) in reads {
            cx.spawn(async move |this, cx| {
                let result = cx
                    .background_executor()
                    .spawn(async move { actions_job::job(&token, &owner, &repo, job) })
                    .await;
                let _ = this.update(cx, |this, cx| {
                    this.ci_steps.finish(job, outcome, result, Instant::now());
                    cx.notify();
                });
            })
            .detach();
        }
    }
}
