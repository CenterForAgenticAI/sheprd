//! What a run goes through: once, or once per pull request or space of a
//! `for_each` trigger, each pass on the same approved plan.

use super::Job;
use crate::{drive::Drive, pr_gate, settings::Settings, spaces};
use sheprd_automation::{
    PrValues, SpaceValues,
    report::{ForEach, RunInput},
};
use sheprd_core_client::agent::Until;
use std::time::Instant;

/// One pass of a run.
pub(super) enum Pass {
    /// A trigger without `for_each`.
    Once,
    Pr(PrValues),
    Space(SpaceValues),
}

impl Pass {
    /// What its steps' summaries start with: `#1862`, or the space's name.
    pub(super) fn label(&self) -> Option<String> {
        match self {
            Self::Once => None,
            Self::Pr(pr) => Some(format!("#{}", pr.number)),
            Self::Space(space) => Some(space.name.clone()),
        }
    }
}

/// The passes of a run, and notes for its detail.
pub(super) type Chosen = (Vec<Pass>, Vec<String>);

/// The passes, with notes for the run's detail; `None` when a `for_each`
/// trigger has nothing to go through; the reason when it cannot tell.
pub(super) fn choose_passes(
    settings: &Settings,
    drive: &Drive,
    job: &Job,
    for_each: Option<ForEach>,
    deadline: Instant,
) -> Result<Option<Chosen>, String> {
    let until = Until {
        deadline,
        stop: &job.stop,
    };
    // Bounded as a step's drive is, so a Herdr that does not answer while
    // the items are listed still ends with a stop or the wall time.
    let drive = &drive.bounded(job.stop.clone(), deadline);
    let (passes, notes): (Vec<Pass>, Vec<String>) = match for_each {
        None => return Ok(Some((vec![Pass::Once], Vec::new()))),
        Some(ForEach::Pr) => {
            let repo = job.repo.as_deref().ok_or_else(|| {
                "a personal script has no repository, so no pull requests to go through".to_owned()
            })?;
            let pane = match &job.input {
                Some(RunInput::Pane(pane)) => Some(pane.as_str()),
                _ => None,
            };
            let prs = pr_gate::passes(repo, settings.gh.as_deref(), drive, pane, until)
                .map_err(|error| format!("could not list the pull requests: {error}"))?;
            (prs.into_iter().map(Pass::Pr).collect(), Vec::new())
        }
        Some(ForEach::Space) => {
            let wanted = match &job.input {
                Some(RunInput::Spaces(ids)) => Some(ids.as_slice()),
                _ => None,
            };
            let chosen = spaces::passes(drive, job.repo.as_deref(), wanted)
                .map_err(|error| format!("could not list the spaces: {error}"))?;
            let mut notes = Vec::new();
            if !chosen.missing.is_empty() {
                notes.push(format!(
                    "no longer open, skipped: {}",
                    chosen.missing.join(", ")
                ));
            }
            if !chosen.over_limit.is_empty() {
                notes.push(format!(
                    "a run goes through at most {} spaces; not run: {}",
                    pr_gate::MAX_PASSES,
                    chosen.over_limit.join(", ")
                ));
            }
            (chosen.passes.into_iter().map(Pass::Space).collect(), notes)
        }
    };
    Ok((!passes.is_empty()).then_some((passes, notes)))
}

/// Why a `for_each` run went through nothing.
pub(super) fn nothing_to_do(job: &Job, for_each: Option<ForEach>) -> String {
    match (&job.input, for_each) {
        (Some(RunInput::Pane(pane)), _) => {
            format!("no open pull request has the agent in pane {pane}")
        }
        (Some(RunInput::Spaces(ids)), _) => {
            format!("none of the spaces is open: {}", ids.join(", "))
        }
        (None, Some(ForEach::Space)) => "no open space belongs to the repository".to_owned(),
        (None, _) => "no open pull request has an opened agent".to_owned(),
    }
}
