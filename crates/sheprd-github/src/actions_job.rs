//! A GitHub Actions job's steps, so a failed or running check can say which
//! step it stopped on. One bounded REST read per job; the caller takes the
//! job from a verified pull request's checks and runs it off the UI thread.

use crate::{ServerToken, http};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use std::time::Duration;

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;

/// Steps kept of one job; GitHub's own limit is far below a real job's need.
pub const MAX_STEPS: usize = 128;
/// Characters kept of a step's name.
const MAX_NAME: usize = 200;
const TIMEOUT: Duration = Duration::from_secs(20);

/// What a job's steps say.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Job {
    pub steps: Vec<Step>,
}

/// One step of a job, in the order it runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub number: u64,
    pub name: String,
    pub state: StepState,
    pub started: Option<DateTime<Utc>>,
    pub completed: Option<DateTime<Utc>>,
}

/// Where a step stands. A job stopped by its time limit leaves the step it
/// was on cancelled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepState {
    // keep-sorted start
    Cancelled,
    Failed,
    Passed,
    Queued,
    Running,
    Skipped,
    // keep-sorted end
}

impl Job {
    /// The step that decided the job: the first that failed, else the first
    /// cancelled, else the one still running.
    pub fn culprit(&self) -> Option<&Step> {
        [StepState::Failed, StepState::Cancelled, StepState::Running]
            .into_iter()
            .find_map(|wanted| self.steps.iter().find(|step| step.state == wanted))
    }
}

impl Step {
    /// How long the step ran, or has run by `now` while it still runs.
    pub fn elapsed(&self, now: DateTime<Utc>) -> Option<Duration> {
        let started = self.started?;
        let end = match self.state {
            StepState::Running => now,
            _ => self.completed?,
        };
        (end - started).to_std().ok()
    }
}

/// Job `job`'s steps in `owner/repo`, which the caller took from a verified
/// pull request. Blocking.
pub fn job(token: &ServerToken, owner: &str, repo: &str, job: u64) -> crate::Result<Job> {
    let path = format!("/repos/{owner}/{repo}/actions/jobs/{job}");
    let raw: RawJob = http::rest("actions job", token, &path, TIMEOUT, || false)?;
    Ok(raw.into())
}

#[derive(Deserialize)]
struct RawJob {
    #[serde(default)]
    steps: Vec<RawStep>,
}

#[derive(Deserialize)]
struct RawStep {
    #[serde(default)]
    number: u64,
    #[serde(default)]
    name: String,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    conclusion: Option<String>,
    #[serde(default)]
    started_at: Option<DateTime<Utc>>,
    #[serde(default)]
    completed_at: Option<DateTime<Utc>>,
}

impl From<RawJob> for Job {
    fn from(raw: RawJob) -> Self {
        Self {
            steps: raw
                .steps
                .into_iter()
                .take(MAX_STEPS)
                .map(Step::from)
                .collect(),
        }
    }
}

impl From<RawStep> for Step {
    fn from(raw: RawStep) -> Self {
        let state = match (raw.status.as_deref(), raw.conclusion.as_deref()) {
            (_, Some("success")) => StepState::Passed,
            (_, Some("failure" | "timed_out" | "action_required")) => StepState::Failed,
            (_, Some("cancelled")) => StepState::Cancelled,
            (_, Some("skipped" | "neutral")) => StepState::Skipped,
            (Some("in_progress"), _) => StepState::Running,
            _ => StepState::Queued,
        };
        Self {
            number: raw.number,
            name: clean(&raw.name),
            state,
            started: raw.started_at,
            completed: raw.completed_at,
        }
    }
}

/// A step's name as display text: one line, no control characters, bounded.
fn clean(name: &str) -> String {
    name.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .filter(|c| !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        .take(MAX_NAME)
        .collect::<String>()
        .trim()
        .to_owned()
}
