//! The daemon's side of `sheprd.on_pr`: once a minute, where the open pull
//! requests of each watched repository stand on GitHub, and a run for those
//! that reached a trigger's state. GitHub is asked on a thread of its own, so
//! a slow answer never holds up the schedules.

use super::Daemon;
use crate::{
    pr_gate::MAX_PASSES,
    pr_watch::{self, Answers, Looked},
    runner::candidate_repos,
    steps::Error,
    store::PrTrigger,
};
use sheprd_automation::{
    PrEvent, PrScope, Schedule,
    report::{InputKind, Reason, RunInput},
};
use sheprd_core_client::agent::Until;
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, TryRecvError},
    },
    thread,
    time::{Duration, Instant},
};

/// How often GitHub is asked about each repository.
const POLL_SECONDS: i64 = 60;
/// The longest wait between two questions about a repository whose answers
/// fail, such as one that is not on GitHub or past the rate limit.
const BACKOFF_SECONDS: i64 = 15 * 60;
/// How long one poll, over every repository, may take.
const POLL_LIMIT: Duration = Duration::from_secs(120);

type Answer = Result<Answers, Error>;

/// When GitHub is asked next, and the question under way.
#[derive(Default)]
pub(super) struct Polls {
    next: i64,
    asking: Option<Asking>,
    failing: HashMap<PathBuf, Failing>,
    /// The last failure to list agents, logged once.
    agents_error: Option<String>,
}

#[cfg(all(test, unix))]
impl Polls {
    pub(super) fn is_asking(&self) -> bool {
        self.asking.is_some()
    }
}

struct Asking {
    answer: mpsc::Receiver<Answer>,
    stop: Arc<AtomicBool>,
}

impl Drop for Asking {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// A repository whose last answer was an error.
struct Failing {
    wait: i64,
    until: i64,
    error: String,
}

/// One active `on_pr` trigger.
struct Wanted {
    path: String,
    index: usize,
    on: PrEvent,
    prs: PrScope,
    batch: bool,
    agents_per_run: u32,
    repo: Option<PathBuf>,
}

impl Daemon<'_> {
    /// Takes GitHub's answer once it is there, and asks again when due.
    pub(super) fn watch_prs(&mut self, paused_all: bool, now: i64) {
        let answered = self
            .pr_polls
            .asking
            .as_ref()
            .map(|asking| asking.answer.try_recv());
        match answered {
            Some(Err(TryRecvError::Empty)) => return,
            Some(Ok(answer)) => {
                self.pr_polls.asking = None;
                self.take_prs(answer, paused_all, now);
            }
            Some(Err(TryRecvError::Disconnected)) => self.pr_polls.asking = None,
            None => {}
        }
        if now < self.pr_polls.next {
            return;
        }
        self.pr_polls.next = now + POLL_SECONDS;
        self.ask_prs(paused_all, now);
    }

    fn ask_prs(&mut self, paused_all: bool, now: i64) {
        let wanted = self.pr_triggers(paused_all);
        let repos = wanted
            .iter()
            .flat_map(|trigger| candidate_repos(&self.store, trigger.repo.as_deref()))
            .collect::<BTreeSet<_>>();
        let failing = &mut self.pr_polls.failing;
        failing.retain(|repo, _| repos.contains(repo));
        let repos = repos
            .into_iter()
            .filter(|repo| failing.get(repo).is_none_or(|failing| failing.until <= now))
            .collect::<Vec<_>>();
        if repos.is_empty() {
            return;
        }
        let with_agents = wanted
            .iter()
            .any(|trigger| trigger.prs == PrScope::WithAgent);
        let stop = Arc::new(AtomicBool::new(false));
        let (sender, answer) = mpsc::channel();
        self.pr_polls.asking = Some(Asking {
            answer,
            stop: stop.clone(),
        });
        let (drive, gh) = (self.drive.clone(), self.settings.gh.clone());
        thread::spawn(move || {
            let deadline = Instant::now() + POLL_LIMIT;
            let until = Until {
                deadline,
                stop: &stop,
            };
            let drive = drive.bounded(stop.clone(), deadline);
            let _ = sender.send(pr_watch::look(
                &repos,
                gh.as_deref(),
                &drive,
                with_agents,
                until,
            ));
        });
    }

    /// Starts the triggers whose pull requests reached their state.
    fn take_prs(&mut self, answer: Answer, paused_all: bool, now: i64) {
        let answer = match answer {
            Ok(answer) => {
                self.pr_polls.agents_error = None;
                answer
            }
            Err(error) => {
                let error = error.to_string();
                if self.pr_polls.agents_error.as_ref() != Some(&error) {
                    self.log
                        .warn(format!("on_pr: could not list the agents: {error}"));
                    self.pr_polls.agents_error = Some(error);
                }
                return;
            }
        };
        let mut looked = Vec::new();
        for (repo, answer) in answer {
            match answer {
                Ok(found) => {
                    self.pr_polls.failing.remove(&repo);
                    looked.push(found);
                }
                Err(error) => self.back_off(repo, error.to_string(), now),
            }
        }
        for trigger in self.pr_triggers(paused_all) {
            if let Err(error) = self.fire_prs(&trigger, &looked, now) {
                self.log.warn(format!("on_pr: {}: {error}", trigger.path));
            }
        }
    }

    /// Waits twice as long before asking about `repo` again, and logs its
    /// error when it is a new one.
    fn back_off(&mut self, repo: PathBuf, error: String, now: i64) {
        let last = self.pr_polls.failing.get(&repo);
        let wait = last.map_or(POLL_SECONDS, |last| (last.wait * 2).min(BACKOFF_SECONDS));
        if last.is_none_or(|last| last.error != error) {
            self.log.warn(format!(
                "on_pr: could not read the pull requests of {}: {error}",
                repo.display()
            ));
        }
        self.pr_polls.failing.insert(
            repo,
            Failing {
                wait,
                until: now + wait,
                error,
            },
        );
    }

    /// Starts `trigger` on the pull requests of `looked` that are in its
    /// state and whose commit it has not fired on.
    fn fire_prs(&mut self, trigger: &Wanted, looked: &[Looked], now: i64) -> crate::Result<()> {
        let key = PrTrigger {
            script: &trigger.path,
            index: trigger.index,
            on: trigger.on,
        };
        let own = candidate_repos(&self.store, trigger.repo.as_deref())
            .iter()
            .filter_map(|repo| crate::github::repo_slug(repo).ok())
            .map(|(owner, name)| format!("{owner}/{name}").to_ascii_lowercase())
            .collect::<HashSet<_>>();
        let limit = trigger.limit(self.settings.caps.max_agents);
        let mut items = Vec::new();
        let mut fired = Vec::new();
        for looked in looked
            .iter()
            .filter(|looked| own.contains(&looked.slug.to_ascii_lowercase()))
        {
            if !self.store.watches_prs(key, &looked.slug)? {
                let already = looked
                    .in_state(trigger.on)
                    .map(|found| (found.pr.number, found.pr.head_sha.as_str()))
                    .collect::<Vec<_>>();
                self.store
                    .start_pr_watch(key, &looked.slug, &already, now)?;
                continue;
            }
            for found in looked
                .in_state(trigger.on)
                .filter(|found| found.within(trigger.prs))
            {
                let (number, head) = (found.pr.number, found.pr.head_sha.as_str());
                if items.len() < limit && !self.store.fired_pr(key, &looked.slug, number, head)? {
                    items.push(looked.item(found));
                    fired.push((looked.slug.as_str(), number, head));
                }
            }
        }
        // A run of the script still going keeps them for a later poll.
        if items.is_empty() || self.live.contains_key(&trigger.path) {
            return Ok(());
        }
        self.start(
            &trigger.path,
            trigger.index,
            Reason::PullRequest,
            None,
            Some(RunInput::new(InputKind::Pr, items)),
        );
        if self.live.contains_key(&trigger.path) {
            for (slug, number, head) in fired {
                self.store.record_fired_pr(key, slug, number, head, now)?;
            }
        }
        Ok(())
    }

    /// The `on_pr` triggers of approved, active scripts. One that is not
    /// stops watching: what happens meanwhile never fires.
    fn pr_triggers(&self, paused_all: bool) -> Vec<Wanted> {
        let mut wanted = Vec::new();
        for (path, script) in &self.loaded {
            let triggers = script
                .plan
                .triggers
                .iter()
                .enumerate()
                .filter_map(|(index, trigger)| match trigger.schedule {
                    Schedule::PullRequest { on, prs } => Some(Wanted {
                        path: path.clone(),
                        index,
                        on,
                        prs,
                        batch: trigger.batch,
                        agents_per_run: script.plan.caps.agents_per_run,
                        repo: script.repo.clone(),
                    }),
                    _ => None,
                })
                .collect::<Vec<_>>();
            if triggers.is_empty() {
                continue;
            }
            let approved = self.store.approved_hash(path).ok().flatten().as_deref()
                == Some(script.fingerprint.hash.as_str());
            let active = !paused_all
                && approved
                && self
                    .store
                    .switch(path)
                    .is_ok_and(|switch| !switch.paused && !switch.disabled);
            if active {
                wanted.extend(triggers);
            } else if let Err(error) = self.store.stop_pr_watch(path) {
                self.log.warn(format!("on_pr: {path}: {error}"));
            }
        }
        wanted
    }
}

impl Wanted {
    /// The most pull requests one run takes: no more than it may start or
    /// prompt agents for, so a burst of failures is spread over several runs
    /// rather than cut off by the caps.
    fn limit(&self, max_agents: u32) -> usize {
        if self.batch || self.agents_per_run == 0 {
            return MAX_PASSES;
        }
        usize::try_from(self.agents_per_run.min(max_agents))
            .unwrap_or(MAX_PASSES)
            .clamp(1, MAX_PASSES)
    }
}
