//! Pull requests a chat watches for its agent (`sheprd chat watch`, and every
//! one the agent opens or pushes to): GitHub is asked on threads of their
//! own, the answers are compared ([`track`]), and what is worth telling is
//! gathered into one update that wakes the agent. All of it is plain code
//! that runs between turns and spends none of the agent's tokens; only the
//! update itself is a prompt.

pub(crate) mod disk;
mod github;
mod inert;
pub(crate) mod load;
mod standing;
#[cfg(test)]
mod tests;
mod track;

pub(crate) use standing::{Ended, Standing};
pub(crate) use track::Check;
#[cfg(test)]
pub(crate) use track::Outcome as CheckOutcome;
pub(crate) use track::Snapshot;
use track::{Event, Outcome, State};
#[cfg(all(test, not(target_env = "musl")))]
pub(crate) use track::{State as PullState, Summary};

use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        mpsc::{self, Receiver, Sender},
    },
    time::{Duration, Instant},
};

use sheprd_chat_protocol::{
    PullRequest, Rejection, github_calls,
    load_watch::Metric,
    nudge,
    watch::{FOOTER, Listed, MAX_WATCHES},
};

/// How often a pull request whose checks run is looked at.
const FAST: Duration = Duration::from_secs(20);
/// How often one whose checks are all done is, for reviews and comments.
const SLOW: Duration = Duration::from_secs(120);
/// [`FAST`] while nudges say when a check ends or a review comes.
const COVERED_FAST: Duration = Duration::from_secs(3 * 60);
/// [`SLOW`] while nudges say what changes. A new conflict with the base,
/// which no nudge names a pull request for, waits this long.
const COVERED_SLOW: Duration = Duration::from_secs(10 * 60);
/// How long after a push checks may take to show up before it slows down.
const STARTING: Duration = Duration::from_secs(15 * 60);
/// How long after a push or a comment of the agent's, which may ask for a
/// review, one is looked for as often as running checks are.
const REVIEWING: Duration = Duration::from_secs(10 * 60);
/// How long a watch lasts after it was last asked for or pushed to.
const LIFETIME: Duration = Duration::from_secs(24 * 60 * 60);
/// The longest wait after failing looks.
const MAX_BACKOFF: Duration = Duration::from_secs(15 * 60);
/// How long an update waits for others that come with it.
const GATHER: Duration = Duration::from_secs(20);
/// The most text one update holds, its footer included; what is past it goes in the next.
const MAX_UPDATE: usize = 8 * 1024;
/// The most lines told of one pull request in an update.
const MAX_LINES: usize = 12;
/// How long an update the chat could not take waits to be sent again.
pub(crate) const RETRY: Duration = Duration::from_secs(10);
/// How often a look under way is checked on.
const CHECK: Duration = Duration::from_millis(500);
/// Pull requests remembered as stopped.
const MAX_MUTED: usize = 64;

pub(crate) const HEADER: &str = sheprd_chat_protocol::Automatic::PullRequests.header();
/// How a look is made: [`github::fetch`] outside tests. The last is since
/// when, in Unix milliseconds, an answer is new enough.
pub(crate) type Fetch = Arc<
    dyn Fn(&PullRequest, &Path, Option<&[String]>, u64) -> Result<Snapshot, String> + Send + Sync,
>;

type Answer = (String, u64, Result<Snapshot, String>);

/// An update for the agent, and the news it tells, kept should the chat
/// not take it.
#[derive(Debug)]
pub(crate) struct Update {
    pub text: String,
    events: Vec<(String, Event)>,
}

pub(crate) struct Watches {
    fetch: Fetch,
    entries: Vec<Watch>,
    /// Stopped ones, which a push does not watch again.
    muted: Vec<String>,
    sender: Sender<Answer>,
    answers: Receiver<Answer>,
    /// Those merged or closed since [`Self::take_ended`].
    ended: Vec<Ended>,
    /// What waits to wake the agent, with the address of its pull request.
    pending: Vec<(String, Event)>,
    due: Option<Instant>,
    next_generation: u64,
    /// The computer being less busy, which the chat may wait for as well.
    pub(crate) loads: [load::LoadWatch; 2],
    /// Disk space being free, which it may wait for too.
    pub(crate) disk: disk::DiskWatch,
    /// What webhooks say changed, read while there is something to watch.
    nudges: nudge::Reader,
}

struct Watch {
    pull: PullRequest,
    each: bool,
    tracker: track::Tracker,
    next: Instant,
    /// When the last look ended.
    looked: Option<Instant>,
    /// How old another chat's answer may be and still do for its next look.
    reuse: Duration,
    /// When it last changed, in Unix milliseconds, as a push or a nudge
    /// said: a look must have begun after. Kept until one succeeds.
    changed_ms: Option<u64>,
    /// [`Self::changed_ms`] as the look under way began.
    asked_ms: Option<u64>,
    /// Its next look waits longer, as nudges say when it changes.
    covered: bool,
    /// A nudge came during a look, whose answer may be from before it.
    again: bool,
    /// When a look under way is checked on next.
    asking: Option<Instant>,
    armed: Instant,
    /// A review may come until then.
    reviewing: Instant,
    failures: u32,
    error: Option<String>,
    generation: u64,
}

impl Watch {
    fn changed(&mut self, at_ms: u64) {
        self.changed_ms = Some(self.changed_ms.map_or(at_ms, |old| old.max(at_ms)));
    }
}

impl std::fmt::Debug for Watches {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Watches")
            .field("watching", &self.entries.len())
            .field("pending", &self.pending.len())
            .finish_non_exhaustive()
    }
}

impl Default for Watches {
    fn default() -> Self {
        #[cfg(not(test))]
        let fetch: Fetch = Arc::new(github::fetch);
        // Tests never reach GitHub unless they say how.
        #[cfg(test)]
        let fetch: Fetch =
            Arc::new(
                |_: &PullRequest, _: &Path, _: Option<&[String]>, _| Err("offline".to_owned()),
            );
        Self::new(fetch)
    }
}

impl Watches {
    pub(crate) fn new(fetch: Fetch) -> Self {
        let (sender, answers) = mpsc::channel();
        Self {
            fetch,
            entries: Vec::new(),
            muted: Vec::new(),
            sender,
            answers,
            ended: Vec::new(),
            pending: Vec::new(),
            due: None,
            next_generation: 0,
            disk: disk::DiskWatch::new(Arc::new(disk::system)),
            loads: Metric::ALL.map(|metric| load::LoadWatch::new(metric, load::system(metric))),
            nudges: nudge::Reader::default(),
        }
    }

    /// Looks sooner at what the nudges in `dir` say changed.
    pub(crate) fn follow_nudges(&mut self, dir: &Path) {
        self.nudges = nudge::Reader::new(dir);
    }

    /// Makes the pull request each new nudge is about due, [`nudge::FLOOR`]
    /// after its last look. After a failed look its own wait stands.
    fn take_nudges(&mut self, now: Instant) {
        if self.entries.is_empty() {
            return;
        }
        let sent = self.nudges.poll(now);
        // Webhooks stopped reporting: timers go back to their own pace.
        for watch in &mut self.entries {
            if watch.covered && !self.nudges.covers(&watch.pull.repo) {
                watch.covered = false;
                // After a failed look its own wait stands.
                if watch.failures == 0 {
                    watch.next = watch.next.min(now);
                }
            }
        }
        for sent in sent {
            for watch in &mut self.entries {
                let head = watch.tracker.last().map_or("", |last| last.head.as_str());
                if !sent.nudge.about_pull(&watch.pull.url, head) {
                    continue;
                }
                // Nudges are numbered by when they were sent.
                watch.changed(sent.seq.min(github_calls::now_ms()));
                if watch.failures > 0 {
                    continue;
                }
                if watch.asking.is_some() {
                    watch.again = true;
                    continue;
                }
                let soonest = watch.looked.map_or(now, |at| now.max(at + nudge::FLOOR));
                watch.next = watch.next.min(soonest);
            }
        }
    }

    /// Watches `pull` as someone asked, also one stopped before.
    pub(crate) fn watch(
        &mut self,
        pull: &PullRequest,
        each: bool,
        now: Instant,
    ) -> Result<(), Rejection> {
        self.muted.retain(|url| *url != pull.url);
        if let Some(watch) = self.find(&pull.url) {
            watch.each |= each;
            watch.armed = now;
            return Ok(());
        }
        self.add(pull, each, now)
    }

    /// Watches `pull`, which the agent opened or pushed to, unless it was
    /// stopped; a push it already watches makes its new checks looked at
    /// soon. A full list takes no more.
    pub(crate) fn arm(&mut self, pull: &PullRequest, now: Instant) {
        if self.muted.contains(&pull.url) {
            return;
        }
        if self.find(&pull.url).is_none() {
            let _ = self.add(pull, false, now);
        } else if let Some(watch) = self.find(&pull.url) {
            watch.armed = now;
            watch.reviewing = now + REVIEWING;
            watch.next = watch.next.min(now + CHECK);
        }
        if let Some(watch) = self.find(&pull.url) {
            watch.changed(github_calls::now_ms());
        }
    }

    /// Looks more often for a while at `pull`, if it is watched: the agent
    /// commented on it, which may ask for a review. After a failed look its
    /// own wait stands.
    pub(crate) fn expect_review(&mut self, pull: &PullRequest, now: Instant) {
        if let Some(watch) = self.find(&pull.url) {
            watch.reviewing = now + REVIEWING;
            if watch.failures == 0 {
                watch.next = watch.next.min(now + FAST);
            }
        }
    }

    /// Stops watching `url`, or every pull request; whether any was.
    pub(crate) fn stop(&mut self, url: Option<&str>) -> bool {
        let before = self.entries.len();
        let mut stopped = Vec::new();
        self.entries.retain(|watch| {
            let keep = url.is_some_and(|url| url != watch.pull.url);
            if !keep {
                stopped.push(watch.pull.url.clone());
            }
            keep
        });
        if let Some(url) = url {
            stopped.push(url.to_owned());
        }
        self.pending.retain(|(url, _)| !stopped.contains(url));
        for url in stopped {
            if !self.muted.contains(&url) {
                if self.muted.len() == MAX_MUTED {
                    self.muted.remove(0);
                }
                self.muted.push(url);
            }
        }
        if self.pending.is_empty() {
            self.due = None;
        }
        self.entries.len() != before
    }

    /// The chat's wait for `metric`.
    pub(crate) fn load(&mut self, metric: Metric) -> &mut load::LoadWatch {
        let [cpu, memory] = &mut self.loads;
        match metric {
            Metric::Cpu => cpu,
            Metric::Memory => memory,
        }
    }

    /// When a wait for the computer has something to do next; `None` when
    /// the chat has none and all it had to tell was taken.
    fn loads_deadline(&self) -> Option<Instant> {
        let loads = self.loads.iter().filter_map(load::LoadWatch::deadline);
        loads.chain(self.disk.deadline()).min()
    }

    /// Stops waiting for the computer; whether the chat was.
    pub(crate) fn stop_loads(&mut self) -> bool {
        self.loads
            .iter_mut()
            .fold(self.disk.stop(), |any, load| load.stop() || any)
    }

    /// Stops every watch without marking any as stopped, so a push watches
    /// it again; whether any was.
    pub(crate) fn clear(&mut self) -> bool {
        let any = self.stop_loads() || !self.entries.is_empty();
        self.entries.clear();
        self.pending.clear();
        self.due = None;
        any
    }

    /// Whether the pull request at `url` is watched.
    pub(crate) fn watching(&self, url: &str) -> bool {
        self.entries.iter().any(|watch| watch.pull.url == url)
    }

    /// How many more pull requests can be watched.
    pub(crate) fn free(&self) -> usize {
        MAX_WATCHES.saturating_sub(self.entries.len())
    }

    fn find(&mut self, url: &str) -> Option<&mut Watch> {
        self.entries.iter_mut().find(|watch| watch.pull.url == url)
    }

    fn add(&mut self, pull: &PullRequest, each: bool, now: Instant) -> Result<(), Rejection> {
        if self.entries.len() >= MAX_WATCHES {
            return Err(Rejection::TooManyPullRequests);
        }
        self.next_generation += 1;
        self.entries.push(Watch {
            pull: PullRequest {
                actions: Vec::new(),
                ..pull.clone()
            },
            each,
            tracker: track::Tracker::default(),
            next: now,
            looked: None,
            reuse: FAST / 2,
            changed_ms: None,
            asked_ms: None,
            covered: false,
            again: false,
            asking: None,
            armed: now,
            reviewing: now + REVIEWING,
            failures: 0,
            error: None,
            generation: self.next_generation,
        });
        Ok(())
    }

    /// Whether nothing is watched or waits to be told.
    pub(crate) fn is_empty(&self) -> bool {
        self.entries.is_empty() && self.pending.is_empty() && self.loads_deadline().is_none()
    }

    /// The pull requests stopped, which a push does not watch again.
    pub(crate) fn muted(&self) -> &[String] {
        &self.muted
    }

    /// Goes on not watching `muted`.
    pub(crate) fn mute(&mut self, mut muted: Vec<String>) {
        muted.truncate(MAX_MUTED);
        self.muted = muted;
    }

    /// Whether a look is under way: its answer has not been taken yet.
    #[cfg(test)]
    pub(crate) fn looking(&self) -> bool {
        self.entries.iter().any(|watch| watch.asking.is_some())
    }

    /// When [`Self::poll`] has something to do next.
    pub(crate) fn deadline(&self) -> Option<Instant> {
        let looks = self
            .entries
            .iter()
            .map(|watch| watch.asking.unwrap_or(watch.next));
        let nudges = self.nudges.next_look().filter(|_| !self.entries.is_empty());
        looks
            .chain(self.due)
            .chain(nudges)
            .chain(self.loads_deadline())
            .min()
    }

    /// Takes the answers that came, starts the looks that are due from
    /// `cwd`, and returns the update due by `now`, if any.
    pub(crate) fn poll(&mut self, now: Instant, cwd: &Path) -> Option<Update> {
        while let Ok((url, generation, answer)) = self.answers.try_recv() {
            self.take(&url, generation, answer, now);
        }
        self.take_nudges(now);
        self.entries
            .retain(|watch| now.saturating_duration_since(watch.armed) < LIFETIME);
        // The allowance is every program's: none asks while GitHub refuses.
        self.start_due(now, cwd, github_calls::pace(None).refused);
        self.flush(now)
    }

    fn start_due(&mut self, now: Instant, cwd: &Path, refused: Option<Duration>) {
        for watch in &mut self.entries {
            if let Some(wait) = refused
                && watch.asking.is_none()
            {
                watch.next = watch.next.max(now + wait);
            }
            match watch.asking {
                Some(at) if now >= at => watch.asking = Some(now + CHECK),
                Some(_) => {}
                None if now >= watch.next => {
                    watch.asking = Some(now + CHECK);
                    let reuse = u64::try_from(watch.reuse.as_millis()).unwrap_or(u64::MAX);
                    let recent = github_calls::now_ms().saturating_sub(reuse);
                    watch.asked_ms = watch.changed_ms;
                    let since = watch.changed_ms.map_or(recent, |at| at.max(recent));
                    look(&self.fetch, &self.sender, watch, cwd.to_path_buf(), since);
                }
                None => {}
            }
        }
    }

    fn take(&mut self, url: &str, generation: u64, answer: Result<Snapshot, String>, now: Instant) {
        let Some(index) = self
            .entries
            .iter()
            .position(|watch| watch.pull.url == url && watch.generation == generation)
        else {
            return;
        };
        let watch = &mut self.entries[index];
        watch.asking = None;
        watch.looked = Some(now);
        let again = std::mem::take(&mut watch.again);
        let snapshot = match answer {
            Ok(snapshot) => snapshot,
            Err(error) => {
                watch.failures = watch.failures.saturating_add(1);
                watch.error = Some(error);
                let backoff = FAST.saturating_mul(1 << watch.failures.min(6));
                watch.next = now + backoff.min(MAX_BACKOFF);
                return;
            }
        };
        watch.failures = 0;
        watch.error = None;
        // One said during the look may not be in its answer.
        if watch.changed_ms == watch.asked_ms {
            watch.changed_ms = None;
        }
        let starting =
            snapshot.checks.is_empty() && now.saturating_duration_since(watch.armed) < STARTING;
        let ended = snapshot.state != State::Open;
        let seen = watch.tracker.last().is_some();
        let each = watch.each;
        let events = watch.tracker.observe(snapshot);
        // Its checks just ended: the look that sums them up is not waited for.
        let settling = watch.tracker.settling();
        // Nor is a commit status, which not every webhook reports.
        let status = watch
            .tracker
            .last()
            .is_some_and(|last| last.checks.iter().any(Check::awaits_status));
        watch.covered = !settling && !status && self.nudges.covers(&watch.pull.repo);
        let running = starting
            || now < watch.reviewing
            || settling
            || watch
                .tracker
                .last()
                .is_some_and(|last| last.checks.iter().any(|c| c.outcome == Outcome::Pending));
        let wait = match (running, watch.covered) {
            (true, false) => FAST,
            (true, true) => COVERED_FAST,
            (false, false) => SLOW,
            (false, true) => COVERED_SLOW,
        };
        let pace = github_calls::pace(None);
        // Another chat's answer from the later half of the wait is as good
        // as one of its own, but adds little to a covered watch's long one.
        watch.reuse = (wait.min(COVERED_FAST) / 2).mul_f32(pace.stretch);
        watch.next = now
            + if again {
                nudge::FLOOR
            } else {
                pace.apply(wait)
            };
        if ended {
            let watch = self.entries.remove(index);
            self.ended.push(Ended {
                standing: Standing::of(&watch),
                seen,
            });
        }
        for event in events.into_iter().filter(|event| event.wakes(each)) {
            if event.urgent() {
                self.due = Some(now);
            }
            self.due.get_or_insert(now + GATHER);
            self.pending.push((url.to_owned(), event));
        }
    }

    /// The update due by `now`: the pull requests whose news fits in
    /// [`MAX_UPDATE`], oldest first; the others are due at once after it.
    fn flush(&mut self, now: Instant) -> Option<Update> {
        if self.due.is_none_or(|due| now < due) || self.pending.is_empty() {
            return None;
        }
        self.due = None;
        let mut urls: Vec<String> = Vec::new();
        for (url, _) in &self.pending {
            if !urls.contains(url) {
                urls.push(url.clone());
            }
        }
        let mut text = String::new();
        let mut events = Vec::new();
        for url in urls {
            let of: Vec<(String, Event)> = self
                .pending
                .iter()
                .filter(|(pending, _)| *pending == url)
                .cloned()
                .collect();
            let block = block(&url, &of);
            if !text.is_empty() && text.len() + block.len() + FOOTER.len() + 4 > MAX_UPDATE {
                self.due = Some(now);
                break;
            }
            if !text.is_empty() {
                text.push_str("\n\n");
            }
            text.push_str(&block);
            self.pending.retain(|(pending, _)| *pending != url);
            events.extend(of);
        }
        text.push_str("\n\n");
        text.push_str(FOOTER);
        Some(Update { text, events })
    }

    /// Takes back `update`, which the chat could not take, for a later try:
    /// a watch stopped meanwhile drops its part. What [`Self::flush`] left out
    /// waits with it: due at once, it would be refused again without a pause.
    pub(crate) fn hold(&mut self, update: Update, now: Instant) {
        let mut events = update.events;
        events.append(&mut self.pending);
        self.pending = events;
        self.due = Some(now + RETRY);
    }

    /// Where the watched pull requests stand, in the order they were added.
    pub(crate) fn standings(&self) -> Vec<Standing> {
        self.entries.iter().map(Standing::of).collect()
    }

    /// The pull requests that were merged or closed since the last call.
    pub(crate) fn take_ended(&mut self) -> Vec<Ended> {
        std::mem::take(&mut self.ended)
    }

    /// The watches as the rail lists them, in the order they were added.
    pub(crate) fn listed(&self) -> Vec<Listed> {
        self.entries
            .iter()
            .map(|watch| {
                let (status, tone) = match (&watch.error, watch.tracker.last()) {
                    (Some(error), _) => (
                        format!("cannot ask GitHub: {error}"),
                        sheprd_chat_protocol::RailTone::Warning,
                    ),
                    (None, Some(snapshot)) => track::status(snapshot),
                    (None, None) => ("looking…".to_owned(), sheprd_chat_protocol::RailTone::Muted),
                };
                Listed {
                    url: watch.pull.url.clone(),
                    status: sheprd_chat_protocol::excerpt::one_line(&status, 120),
                    tone,
                    outside: watch.tracker.outside(),
                }
            })
            .collect()
    }
}

/// Asks about `watch`'s pull request on a thread of its own.
fn look(fetch: &Fetch, sender: &Sender<Answer>, watch: &Watch, cwd: PathBuf, since_ms: u64) {
    let fetch = Arc::clone(fetch);
    let tx = sender.clone();
    let pull = watch.pull.clone();
    let generation = watch.generation;
    let known: Option<Vec<String>> = watch.tracker.last().map(|last| {
        let ids = last.summaries.iter().map(|summary| summary.id.clone());
        ids.collect()
    });
    let spawned = std::thread::Builder::new()
        .name("sheprd-watch".into())
        .spawn(move || {
            let answer = fetch(&pull, &cwd, known.as_deref(), since_ms);
            // A chat that ended has nobody to tell.
            let _ = tx.send((pull.url, generation, answer));
        });
    if let Err(error) = spawned {
        let _ = sender.send((
            watch.pull.url.clone(),
            generation,
            Err(format!("cannot start a look: {error}")),
        ));
    }
}

/// What the agent reads of one pull request's `events`: every one, but
/// past [`MAX_LINES`] checks' news only counted.
fn block(url: &str, events: &[(String, Event)]) -> String {
    let name = PullRequest::parse(url)
        .map(|pull| format!("{}#{}", pull.repo, pull.number))
        .unwrap_or_default();
    let mut text = format!("{name} ({url}):");
    let checks = events.iter().filter(|(_, event)| event.of_a_check());
    let (mut failed, mut passed) = (0, 0);
    for (index, (_, event)) in checks.enumerate() {
        if index < MAX_LINES {
            text.push_str("\n- ");
            text.push_str(&event.line());
        } else if matches!(event, Event::CheckPassed { .. }) {
            passed += 1;
        } else {
            failed += 1;
        }
    }
    if failed + passed > 0 {
        text.push_str(&format!(
            "\n- {failed} more checks failed and {passed} passed; `gh pr checks {url}` lists them."
        ));
    }
    for (_, event) in events.iter().filter(|(_, event)| !event.of_a_check()) {
        text.push_str("\n- ");
        text.push_str(&event.line());
    }
    text
}
