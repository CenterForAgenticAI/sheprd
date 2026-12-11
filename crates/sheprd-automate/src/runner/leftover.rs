//! The pull requests an `on_pr` run was started on and did not get to. The
//! daemon records them as fired when the run starts; those put back here
//! fire again on a later poll, so no cap or lost connection drops one.

use super::{Halt, Job, passes::Pass};
use crate::{
    github,
    store::{PrTrigger, Store},
};
use sheprd_automation::{Schedule, TriggerPlan, report::ItemRef};
use std::path::{Path, PathBuf};

/// A pull request by its checkout and number.
type Pr = (PathBuf, u64);

pub(super) struct Leftover<'a> {
    store: &'a Store,
    job: &'a Job,
    schedule: &'a Schedule,
    /// Those of each pass; empty unless the daemon started the run.
    passes: Vec<Vec<Pr>>,
}

impl<'a> Leftover<'a> {
    pub(super) fn new(
        store: &'a Store,
        job: &'a Job,
        trigger: &'a TriggerPlan,
        passes: &[Pass],
    ) -> Self {
        let passes = passes
            .iter()
            .map(|pass| match pass {
                _ if !job.on_pr => Vec::new(),
                Pass::Pr(pr) => vec![(PathBuf::from(&pr.repo), pr.number)],
                Pass::Batch { .. } => selected(job),
                _ => Vec::new(),
            })
            .collect();
        Self {
            store,
            job,
            schedule: &trigger.schedule,
            passes,
        }
    }

    /// Puts back every pull request from pass `first` on.
    pub(super) fn put_back(&self, first: usize) {
        for pass in self.passes.iter().skip(first) {
            put_back(self.store, self.job, self.schedule, pass);
        }
    }

    /// Puts back what `halt` kept the run from in pass `index` and after it,
    /// and answers whether the run ends there. A pass that already started or
    /// prompted an agent is not repeated. The script's own cap reached in the
    /// first pass would be reached again, so that stays the script's error.
    pub(super) fn put_back_capped(&self, index: usize, halt: Halt, started: bool) -> bool {
        if !self.job.on_pr || (index == 0 && halt == Halt::AgentsPerRun) {
            return false;
        }
        self.put_back(index + usize::from(started));
        true
    }
}

/// Puts back everything the run was started on.
pub(super) fn put_back_all(store: &Store, job: &Job, schedule: &Schedule) {
    if job.on_pr {
        put_back(store, job, schedule, &selected(job));
    }
}

fn selected(job: &Job) -> Vec<Pr> {
    job.input
        .iter()
        .flat_map(|input| &input.items)
        .filter_map(|item| match item {
            ItemRef::Pr {
                repo: Some(repo),
                number: Some(number),
                ..
            } => Some((PathBuf::from(repo), *number)),
            _ => None,
        })
        .collect()
}

fn put_back(store: &Store, job: &Job, schedule: &Schedule, prs: &[Pr]) {
    let Schedule::PullRequest { on, .. } = *schedule else {
        return;
    };
    let trigger = PrTrigger {
        script: &job.path,
        index: job.trigger,
        on,
    };
    for (repo, number) in prs {
        if let Ok((owner, name)) = github::repo_slug(Path::new(repo)) {
            let _ = store.forget_fired_pr(trigger, &format!("{owner}/{name}"), *number);
        }
    }
}
