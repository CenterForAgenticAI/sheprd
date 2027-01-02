//! One window's PR prefetch: what to ask GitHub and when, over the answers
//! every window shares (see `store`).
//!
//! What was found outlives the connection it was found over: a reconnect,
//! another device, or a renewed token stops the work in flight but keeps the
//! last answers on screen, so a failing or rate-limited refresh never blanks
//! them. Only signing out forgets them.
//!
//! How often a checkout is asked depends on what it last showed: a pull
//! request with checks running every [`REFRESH`], a quiet one or none every
//! [`QUIET_REFRESH`], a merged or closed one every [`SETTLED_REFRESH`]. The
//! workspace being viewed is asked sooner, and an inactive window waits
//! [`IDLE_STRETCH`] times longer.

use super::{
    Input, Lookup, Origin, PullRequest, State,
    batch::{BATCH_LIMIT, Batch},
    lookup::{Finished, Prefetch},
    model::{MergeState, Outcome},
    store::{Entry, Store, View},
};
use chrono::{DateTime, DurationRound as _, Local, TimeDelta};
use sheprd_client::github_calls;
use std::{
    cell::{Ref, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

pub(super) use super::store::CACHE_LIMIT;
pub(super) const REFRESH: Duration = Duration::from_secs(90);
pub(super) const QUIET_REFRESH: Duration = Duration::from_secs(300);
pub(super) const SETTLED_REFRESH: Duration = Duration::from_secs(1800);
const MISSING_REFRESH: Duration = Duration::from_secs(15);
pub(super) const ERROR_BACKOFF: Duration = Duration::from_secs(300);
/// How long a repository the credential cannot see waits before one branch
/// asks again. Becoming visible takes a user action (installing the GitHub
/// App, a new token), and opening the Git menu asks sooner.
pub(super) const HIDDEN_BACKOFF: Duration = Duration::from_secs(1800);
pub(super) const IDLE_STRETCH: u32 = 5;
/// How much longer a lookup waits while nudges say when its pull request
/// changes: its timer only makes up for a delivery that never came. No more
/// than [`IDLE_STRETCH`], within which an answer still counts as live.
pub(super) const COVERED_STRETCH: u32 = 3;
/// How long a device's reported answers stand before another report
/// replaces them; only bounds which entries the cache evicts first.
const REPORTED_DUE: Duration = Duration::from_secs(600);

/// How many checkouts one request asks for.
pub(super) struct BatchSize(pub(super) usize);

impl Default for BatchSize {
    fn default() -> Self {
        Self(BATCH_LIMIT)
    }
}

/// The scope includes selection epoch, connection generation and daemon boot.
/// Token allocation identity is an additional auth generation, never token text.
#[derive(Default)]
pub struct Cache {
    pub(super) store: Rc<RefCell<Store>>,
    pub(super) prefetch: Prefetch,
    pub(super) queue: std::collections::VecDeque<Input>,
    /// The checkouts of the batch in flight.
    pub(super) active: Vec<Input>,
    active_since: Option<Instant>,
    pub(super) scope: Option<(u64, u64, String)>,
    pub(super) token: Option<crate::Tokens>,
    /// Whose lookups run.
    pub(super) view: View,
    /// The reported view the menus read instead, while the device reports
    /// its own and an account here fills in what it leaves out.
    shown: Option<View>,
    pub(super) batch: BatchSize,
    pub(super) next_scan: Option<Instant>,
    /// No window of this cache is in front, so routine refreshes wait longer.
    pub idle: bool,
    /// Only this window's accounts. Another window may have different routes.
    paces: Vec<(String, github_calls::Pace)>,
    /// The store's revision this window last showed.
    pub(super) seen: u64,
    /// Last paint check, so a rate-limit countdown updates even without replies.
    last_poll: Option<Instant>,
    pub cursor: usize,
}

impl Drop for Cache {
    fn drop(&mut self) {
        self.release_active();
    }
}

/// How long an answer stays fresh: the less a pull request can still change,
/// the less often it is asked about. GitHub works out whether an open pull
/// request can merge only once asked, answering UNKNOWN until then, and again
/// after every push to its base; it is reread as soon as running checks are,
/// so merge conflicts show on the next read rather than a quiet wait later.
fn freshness(value: Option<&PullRequest>) -> Duration {
    match value {
        Some(pr) if matches!(pr.state, State::Merged | State::Closed) => SETTLED_REFRESH,
        Some(pr)
            if pr.merge_state_status == MergeState::Unknown
                || pr.lacks_layers()
                || pr
                    .check_list()
                    .any(|(_, outcome)| outcome == Outcome::Pending) =>
        {
            REFRESH
        }
        _ => QUIET_REFRESH,
    }
}

impl Cache {
    /// A cache over the store the app's windows share.
    pub fn shared(store: Rc<RefCell<Store>>) -> Self {
        let mut cache = Self::default();
        cache.store = store;
        cache
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn seed_rate_limit(&mut self, login: &str, until: Instant) {
        self.store.borrow_mut().set_pause(
            login,
            until,
            Some(&crate::Error::RateLimit { reset: None }),
        );
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn seed(&mut self, input: Input, value: PullRequest, now: Instant) {
        let mut store = self.store.borrow_mut();
        store
            .entries
            .retain(|entry| entry.view != self.view || entry.input != input);
        store.record(
            &self.view,
            input,
            Some(Some(value)),
            None,
            (now, now + REFRESH),
        );
        store.prune_pull_requests();
    }

    /// Fixture: a finished lookup that found no pull request.
    #[cfg(any(test, feature = "test-support"))]
    pub fn seed_none(&mut self, input: Input, now: Instant) {
        let mut store = self.store.borrow_mut();
        store
            .entries
            .retain(|entry| entry.view != self.view || entry.input != input);
        store.record(&self.view, input, Some(None), None, (now, now + REFRESH));
        store.prune_pull_requests();
    }

    /// Forgets this account set's answers and its accounts' pauses, for
    /// signing out.
    pub fn clear(&mut self) {
        self.suspend();
        if let Ok(mut store) = self.store.try_borrow_mut() {
            let logins = self.token.iter().flat_map(crate::Tokens::logins);
            store.forget(&self.view.login, logins);
        }
        self.scope = None;
        self.token = None;
        self.shown = None;
        self.view = View::default();
        self.cursor = 0;
    }

    /// Stops the batch in flight and the queued lookups but keeps what was
    /// found and any pause, for a connection that dropped or changed. A late
    /// answer to the stopped batch is discarded by its generation.
    pub fn suspend(&mut self) {
        self.prefetch.clear();
        self.paces.clear();
        self.queue.clear();
        self.release_active();
        self.next_scan = None;
    }

    fn release_active(&mut self) {
        let active = std::mem::take(&mut self.active);
        if let Ok(mut store) = self.store.try_borrow_mut() {
            store.release(&self.view, &active);
        }
    }

    /// A different account, device, connection, daemon boot, or renewed token
    /// stops the work in flight and keeps what was found, each entry under
    /// the device and account it belongs to. Returns whether the scope changed.
    pub fn scope(
        &mut self,
        scope: (u64, u64, String),
        token: impl Into<crate::Tokens>,
        login: &str,
        origin: Origin,
    ) -> bool {
        let token = token.into();
        let changed = self.scope.as_ref() != Some(&scope)
            || self.view.origin != origin
            || self.view.login != login
            || self.token.as_ref().is_none_or(|old| !old.same(&token));
        if changed {
            self.suspend();
            self.scope = Some(scope);
            self.token = Some(token);
            self.view = View {
                origin,
                login: login.to_owned(),
            };
        }
        changed
    }

    /// Shows `view`, a device whose own computer reports its checkouts' pull
    /// requests ([`Self::report`]), in place of lookups: nothing is asked
    /// of GitHub for it, and the menus read its reported answers.
    pub fn show_reported(&mut self, view: View) -> bool {
        if self.scope.is_none() && self.token.is_none() && self.shown.is_none() && self.view == view
        {
            return false;
        }
        self.suspend();
        self.scope = None;
        self.token = None;
        self.shown = None;
        self.view = view;
        true
    }

    /// Has the menus read `view`, the selected device's reported answers,
    /// while lookups under [`Self::scope`] go on for the checkouts it does
    /// not answer; `None` reads those lookups alone.
    pub fn fill_in(&mut self, view: Option<View>) -> bool {
        if self.shown == view {
            return false;
        }
        self.shown = view;
        true
    }

    /// Has `reported` show `own`'s answers for the checkouts its device's
    /// report leaves out. Whether that changed.
    pub fn stand_behind(&mut self, reported: &View, own: Option<View>) -> bool {
        self.store
            .try_borrow_mut()
            .is_ok_and(|mut store| store.stand_behind(reported, own))
    }

    /// The view the menus read.
    fn reading(&self) -> &View {
        self.shown.as_ref().unwrap_or(&self.view)
    }

    /// Whether the device itself answers `input`, so nothing is asked here.
    fn reported(&self, store: &Store, input: &Input) -> bool {
        self.shown
            .as_ref()
            .is_some_and(|view| store.answered(view, input).is_some())
    }

    /// Replaces `view`'s answers with what its device reported: each
    /// checkout's pull request, or none. Checkouts the report leaves out
    /// are forgotten, as a lookup's gone checkouts are.
    pub fn report(
        &mut self,
        view: &View,
        answers: Vec<(Input, Option<PullRequest>)>,
        now: Instant,
    ) {
        let Ok(mut store) = self.store.try_borrow_mut() else {
            return;
        };
        store.entries.retain(|entry| {
            &entry.view != view || answers.iter().any(|(input, _)| input == &entry.input)
        });
        for (input, value) in answers {
            store.record(view, input, Some(value), None, (now, now + REPORTED_DUE));
        }
        store.prune_pull_requests();
        store.mark_reported(view);
        store.changed();
    }

    /// Drops this device's checkouts that are gone. Other devices' entries
    /// wait to be seen again, bounded by [`CACHE_LIMIT`] with the rest.
    pub fn retain(&mut self, current: impl Fn(&Input) -> bool) {
        self.queue.retain(&current);
        let (kept, gone) = std::mem::take(&mut self.active)
            .into_iter()
            .partition(|input| current(input));
        // The rest of the batch is still answered; a gone checkout's answer
        // is ignored when it arrives.
        self.active = kept;
        let Ok(mut store) = self.store.try_borrow_mut() else {
            return;
        };
        store.release(&self.view, &gone);
        let view = &self.view;
        store
            .entries
            .retain(|entry| &entry.view != view || current(&entry.input));
        store.prune_pull_requests();
    }

    pub fn scan_due(&self, now: Instant) -> bool {
        self.next_scan.is_none_or(|next| now >= next)
    }

    /// The workspace being viewed is asked sooner than the rest: a pull
    /// request may have been opened for an empty one, and an open one's
    /// reviews move while it is looked at. Errors keep their backoff and a
    /// merged or closed pull request its own. Only the background poll calls
    /// this, never rendering, and it does not change queue fairness.
    pub fn expire_viewed(&mut self, input: &Input, now: Instant) {
        let Ok(mut store) = self.store.try_borrow_mut() else {
            return;
        };
        let wait = {
            let Some(entry) = store.entry(&self.view, input) else {
                return;
            };
            if entry.message.is_some() {
                return;
            }
            match store.value(entry) {
                None => MISSING_REFRESH,
                Some(pr) if pr.state == State::Open => REFRESH,
                Some(_) => return,
            }
        };
        let Some(entry) = store.entry_mut(&self.view, input) else {
            return;
        };
        // Not urgent: an inactive window stretches this wait like any other.
        if now >= entry.checked + wait {
            entry.due = entry.due.min(now);
        }
    }

    /// Publish the completed action to every window, even if focus moved.
    pub fn mark_merged(&mut self, url: &str) {
        if let Ok(mut store) = self.store.try_borrow_mut() {
            store.mark_merged(url);
        }
    }

    /// Lets lookups in `repos` (`owner/name`, lowercase) wait longer, as
    /// nudges report what changes there; the others keep their own pace.
    pub fn cover(&self, repos: &std::collections::BTreeSet<String>) {
        if let Ok(mut store) = self.store.try_borrow_mut() {
            store.cover(repos);
        }
    }

    /// Slows lookups as the hourly allowance of this window's accounts runs
    /// short, which every program here spends, and stops while it is spent.
    pub fn keep_pace(&mut self, now: Instant) {
        let Some(token) = &self.token else {
            return;
        };
        let paces: Vec<_> = token
            .logins()
            .map(|login| (login.to_owned(), github_calls::glance(Some(login))))
            .collect();
        self.apply_paces(paces, now);
    }

    pub(super) fn apply_paces(&mut self, paces: Vec<(String, github_calls::Pace)>, now: Instant) {
        self.paces = paces;
        if let Ok(mut store) = self.store.try_borrow_mut() {
            for (login, pace) in &self.paces {
                if let Some(refused) = pace.refused
                    && store.pause(login, now).is_none()
                {
                    let error = crate::Error::RateLimit { reset: None };
                    store.set_pause(login, now + refused, Some(&error));
                }
            }
        }
    }

    /// When an entry is next due: its own time, stretched for an idle window or
    /// a repository webhooks report on, and as the hourly allowance runs short,
    /// unless someone asked for it. Never more than [`IDLE_STRETCH`], within
    /// which an answer still counts as live.
    fn due(&self, store: &Store, entry: &Entry) -> Instant {
        let wait = entry.due.saturating_duration_since(entry.checked);
        if entry.urgent {
            return entry.checked + wait;
        }
        let stretch = if self.idle {
            IDLE_STRETCH
        } else if store.covers(entry) {
            COVERED_STRETCH
        } else {
            1
        };
        let pace = self
            .paces
            .iter()
            .find(|(login, _)| entry.account.as_ref() == Some(login))
            .map_or(1., |(_, pace)| pace.stretch);
        let stretch = (stretch as f32 * pace).min(IDLE_STRETCH as f32);
        entry.checked + wait.mul_f32(stretch)
    }

    /// Asks sooner about the checkouts nudge number `seq` `concerns`, given
    /// each one's repository (`owner/name`, once a lookup identified it) and
    /// pull request as last read; see [`Store::nudge`].
    pub fn nudge(
        &mut self,
        seq: u64,
        concerns: impl Fn(&Input, Option<&str>, Option<&PullRequest>) -> bool,
        now: Instant,
    ) {
        if let Ok(mut store) = self.store.try_borrow_mut() {
            store.nudge(seq, concerns, now);
        }
    }

    /// Request fresh details without discarding the visible value or interrupting
    /// an in-flight lookup. The poll task still owns dispatch and account backoff.
    pub fn refresh(&mut self, input: Input, now: Instant) {
        super::shared::invalidate_checkout(&self.view.origin, &input);
        if self.active.contains(&input) {
            return;
        }
        if let Ok(mut store) = self.store.try_borrow_mut() {
            if let Some(entry) = store.entry_mut(&self.view, &input) {
                entry.due = now;
                entry.urgent = true;
            }
            // Asking explicitly is how a newly installed App is noticed.
            if let Some(key) = &input.repo_key {
                store.unhide(&self.view, key);
            }
        }
        self.queue.retain(|queued| queued != &input);
        self.queue.truncate(CACHE_LIMIT - 1);
        self.queue.push_front(input);
        // Let the next poll dispatch this priority request before a routine scan
        // replaces the queue with the snapshot's round-robin order.
        self.next_scan = Some(now + Duration::from_secs(1));
    }

    pub fn schedule(&mut self, inputs: impl IntoIterator<Item = Input>, now: Instant) {
        self.next_scan = Some(now + Duration::from_secs(1));
        // Replace queued metadata, not an unbounded history of snapshot changes.
        self.queue.clear();
        let Ok(store) = self.store.try_borrow() else {
            return;
        };
        for input in inputs {
            if self.queue.len() == CACHE_LIMIT {
                break;
            }
            if !self.active.contains(&input)
                && !self.reported(&store, &input)
                && !store.asking(&self.view, &input)
                && !self.queue.contains(&input)
                && store
                    .entry(&self.view, &input)
                    .is_none_or(|entry| now >= self.due(&store, entry))
            {
                self.queue.push_back(input);
            }
        }
    }

    /// Collects and dispatches lookups. Whether anything this window shows
    /// changed, including answers another window recorded.
    pub fn poll(&mut self, now: Instant) -> bool {
        let changed = self.dispatch(now, super::shared::enabled());
        let countdown_changed = self.poll_countdown(now);
        let Ok(store) = self.store.try_borrow() else {
            return changed || countdown_changed;
        };
        let shown = std::mem::replace(&mut self.seen, store.revision);
        changed || shown != store.revision || countdown_changed
    }

    /// Advances only the visible pause clock, including while disconnected.
    /// Never collects or dispatches requests, so suspended caches stay suspended.
    pub fn poll_countdown(&mut self, now: Instant) -> bool {
        let Ok(store) = self.store.try_borrow() else {
            return false;
        };
        let previous = self.last_poll.replace(now);
        previous.is_some_and(|previous| {
            store
                .pauses
                .iter()
                .filter(|pause| pause.rate_limited)
                .any(|pause| {
                    let minutes = |at: Instant| {
                        (at < pause.until).then(|| (pause.until - at).as_secs().div_ceil(60).max(1))
                    };
                    minutes(previous) != minutes(now)
                })
        })
    }

    pub(super) fn dispatch(&mut self, now: Instant, saved_reads: bool) -> bool {
        let mut changed = self.collect(now);
        let Some(token) = self.token.clone().filter(|_| self.active.is_empty()) else {
            return changed;
        };
        let Ok(mut store) = self.store.try_borrow_mut() else {
            return changed;
        };
        // With no live readers, only missing views can benefit from a
        // disk lookup. An authentication pause never permits restoration.
        let paused: Vec<_> = token
            .logins()
            .filter_map(|login| {
                store
                    .pauses
                    .iter()
                    .find(|p| p.login == login && now < p.until)
                    .cloned()
            })
            .collect();
        let all_paused = paused.len() == token.logins().count();
        if all_paused && (!saved_reads || !paused.iter().any(|p| p.rate_limited)) {
            return changed;
        }
        let mut batch = Vec::new();
        let mut remaining = self.queue.len();
        while remaining > 0
            && batch.len() < self.batch.0.max(1)
            && let Some(input) = self.queue.pop_front()
        {
            remaining -= 1;
            if all_paused && store.entry(&self.view, &input).is_some() {
                self.queue.push_back(input);
                continue;
            }
            if self.reported(&store, &input) {
                continue;
            }
            // A hidden repository's branches wait with it, without asking.
            if let Some((until, message)) = store.hidden_for(&self.view, &input, now) {
                store.record(&self.view, input, None, Some(message), (now, until));
                changed = true;
                continue;
            }
            let existing = store.entry(&self.view, &input);
            if existing.is_some_and(|entry| now < self.due(&store, entry))
                || (existing.is_none()
                    && store.entries.len() == CACHE_LIMIT
                    && store.entries.iter().all(|entry| now < entry.due))
                || store.asking(&self.view, &input)
                || batch.contains(&input)
            {
                continue;
            }
            batch.push(input);
        }
        if batch.is_empty() {
            return changed;
        }
        store
            .asking
            .extend(batch.iter().map(|input| (self.view.clone(), input.clone())));
        store.changed();
        drop(store);
        self.cursor = self.cursor.wrapping_add(batch.len());
        self.prefetch
            .request(batch.clone(), self.view.origin.clone(), token, paused);
        self.active = batch;
        self.active_since = Some(now);
        // Send it now; only a worker that cannot start answers here.
        self.collect(now);
        true
    }

    /// Records the batch in flight once it is answered.
    fn collect(&mut self, now: Instant) -> bool {
        // Borrowed before the answer is taken, so it is never taken and lost.
        let Ok(mut store) = self.store.try_borrow_mut() else {
            return false;
        };
        let Some(finished) = self.prefetch.poll() else {
            return false;
        };
        let started = self.active_since.take().unwrap_or(now);
        let active = std::mem::take(&mut self.active);
        store.release(&self.view, &active);
        let mut cached = Vec::new();
        let (found, failed, routes) = match finished {
            Finished::Answered(batch) => {
                // Rate/auth failures pause the account that hit them, never
                // the others; a bad local repo must not prevent the remaining
                // workspaces from being prefetched.
                for paused in &batch.paused {
                    let reason = batch
                        .failed
                        .iter()
                        .filter(|(inputs, _)| {
                            inputs.iter().any(|input| paused.inputs.contains(input))
                        })
                        .map(|(_, error)| error)
                        .chain(batch.found.iter().filter_map(|(input, result)| {
                            result
                                .as_ref()
                                .err()
                                .filter(|_| paused.inputs.contains(input))
                        }))
                        .max_by_key(|error| matches!(error, crate::Error::RateLimit { .. }));
                    let shared = batch
                        .cached
                        .iter()
                        .any(|c| c.paused.is_some() && paused.inputs.contains(&c.input))
                        .then(|| super::shared::rate_error(paused.cooldown));
                    store.set_pause(
                        &paused.login,
                        now + paused.cooldown,
                        reason.or(shared.as_ref()),
                    );
                }
                // A paused account's checkouts wait for it, saying why.
                for (input, login) in batch.held {
                    if !active.contains(&input) {
                        continue;
                    }
                    if let Some((until, reason)) = store.pause(&login, now) {
                        let message = paused(until - now, reason, Local::now());
                        store.hold(&self.view, input, message, (now, until));
                    }
                }
                // Checkouts the batch had no time to prepare stay due and are
                // asked in a later one.
                cached = batch.cached;
                let Batch {
                    found,
                    failed,
                    routes,
                    ..
                } = batch;
                let failed = failed
                    .into_iter()
                    .map(|(inputs, error)| (inputs, error.to_string()))
                    .collect();
                (found, failed, routes)
            }
            Finished::Failed(message) => (
                Vec::new(),
                vec![(active.clone(), message.to_owned())],
                Vec::new(),
            ),
        };
        for (input, result) in found {
            if !active.contains(&input) {
                continue;
            }
            match result {
                Ok(mut value) => {
                    let hit = cached.iter().find(|hit| hit.input == input);
                    let age = hit.map_or(Duration::ZERO, |h| h.age);
                    let observed = now.checked_sub(age).unwrap_or(started);
                    let started = observed.min(started);
                    if let Some(pr) = &mut value {
                        store.reconcile_draft(pr, started);
                    }
                    let (message, due) = match hit.and_then(|h| h.paused) {
                        Some(wait) => (
                            Some(paused(
                                wait,
                                Some("GitHub rate limit reached."),
                                Local::now(),
                            )),
                            now + wait,
                        ),
                        None => (None, now + freshness(value.as_ref()).saturating_sub(age)),
                    };
                    store.record_at(
                        &self.view,
                        input,
                        Some(value),
                        message,
                        (started, observed, due),
                    );
                }
                Err(error) => {
                    let message = error.to_string();
                    if let crate::Error::RepositoryHidden { repository, .. } = error
                        && let Some(repo_key) = input.repo_key.clone()
                    {
                        let until = now + HIDDEN_BACKOFF;
                        store.hide(&self.view, (repository, repo_key), message.clone(), until);
                        store.record(&self.view, input, None, Some(message), (now, until));
                    } else {
                        let due = now + ERROR_BACKOFF;
                        store.record(&self.view, input, None, Some(message), (now, due));
                    }
                }
            }
        }
        for (inputs, message) in failed {
            for input in inputs.into_iter().filter(|input| active.contains(input)) {
                let due = now + ERROR_BACKOFF;
                store.record(&self.view, input, None, Some(message.clone()), (now, due));
            }
        }
        for (input, route) in routes {
            if let Some(entry) = store.entry_mut(&self.view, &input) {
                entry.repository = route.repository;
                entry.account = Some(route.account);
            }
        }
        true
    }

    /// Whether a lookup for `input` is in flight or queued to dispatch, so the
    /// chrome can say it is waiting on GitHub. A paused account is not loading.
    pub fn loading(&self, input: &Input, now: Instant) -> bool {
        let Ok(store) = self.store.try_borrow() else {
            return false;
        };
        self.active.contains(input)
            || store.asking(&self.view, input)
            || (self
                .token
                .as_ref()
                .is_some_and(|token| pause(&store, token, now).is_none())
                && self.queue.contains(input))
    }

    /// Remaining rate-limit pause for an account, shared across windows.
    /// Authentication and repository-access failures are not rate limits.
    pub fn rate_limit_wait(&self, login: &str, now: Instant) -> Option<Duration> {
        self.store
            .try_borrow()
            .ok()?
            .pauses
            .iter()
            .find(|pause| pause.login == login && pause.rate_limited && now < pause.until)
            .map(|pause| pause.until - now)
    }

    /// Pure cache read for chrome painted every frame: never schedules work and
    /// never reorders the cache, so rendering cannot start a request. `view`
    /// is the device the row's checkout is on and its account set, which need
    /// not be the selected device's: each device's answers are kept apart, so
    /// the same path and branch on two hosts never share one.
    pub fn peek(&self, view: &View, repo_key: &str, branch: &str) -> Option<Ref<'_, PullRequest>> {
        let input = Input {
            checkout: None,
            repo_key: Some(repo_key.to_owned()),
            branch: branch.to_owned(),
        };
        self.peek_input(view, &input)
    }

    /// Changes whenever any window's lookup may have changed an answer, for
    /// a view that prepared its text from them.
    pub fn revision(&self) -> u64 {
        self.store
            .try_borrow()
            .map_or(self.seen, |store| store.revision)
    }

    /// Pure cache read of exactly `input`'s pull request, as `peek` is for a
    /// row named by daemon metadata. A local space without that metadata is
    /// looked up by its directory, which only its own input matches.
    /// The pull request at `url` that any window's lookup found, whichever
    /// checkout and account asked: what a pull request known only by its
    /// address, such as one an agent worked on, can show of itself.
    pub fn by_url(&self, url: &str) -> Option<Ref<'_, PullRequest>> {
        let store = self.store.try_borrow().ok()?;
        Ref::filter_map(store, |store| store.by_url(url)).ok()
    }

    /// Every pull request the windows' lookups hold, once each, for reading
    /// their descriptions ahead of time.
    pub fn listed(&self) -> Vec<super::Listed> {
        self.store
            .try_borrow()
            .map_or_else(|_| Vec::new(), |store| store.listed())
    }

    /// Retain the shared answers while a write outlives its window.
    pub fn shared_store(&self) -> Rc<RefCell<Store>> {
        self.store.clone()
    }

    /// Keeps `pr`, read from GitHub by its address because no lookup here
    /// refreshes it, as the one answer [`Self::by_url`] and every checkout
    /// at that address give until something fresher comes.
    /// Returns false if the read could not be stored or raced a draft change.
    pub fn record_read(&self, pr: PullRequest, started: Instant, now: Instant) -> bool {
        let Ok(mut store) = self.store.try_borrow_mut() else {
            return false;
        };
        store.record_read(pr, started, now)
    }

    /// Whether a checkout's lookup here, which refreshes on its own, holds
    /// the pull request at `url`, rather than [`Self::by_url`] answering only
    /// from what it remembers of a dropped one or what another device
    /// reported, which carries no checks.
    pub fn has_live(&self, url: &str) -> bool {
        self.store
            .try_borrow()
            .is_ok_and(|store| store.live_by_url(url))
    }

    pub fn peek_input(&self, view: &View, input: &Input) -> Option<Ref<'_, PullRequest>> {
        let store = self.store.try_borrow().ok()?;
        Ref::filter_map(store, |store| {
            store
                .entry(view, input)
                .and_then(|entry| store.value(entry))
        })
        .ok()
    }

    /// Whether the listed checkout's commits ending at `head` still need a
    /// pull request, as `peek` names a row. See [`Store::entry_unopened`].
    pub fn unopened(&self, view: &View, repo_key: &str, branch: &str, head: &str) -> bool {
        let input = Input {
            checkout: None,
            repo_key: Some(repo_key.to_owned()),
            branch: branch.to_owned(),
        };
        self.unopened_input(view, &input, head)
    }

    /// [`Self::unopened`] for exactly `input`, as `peek_input` reads it.
    pub fn unopened_input(&self, view: &View, input: &Input, head: &str) -> bool {
        self.store.try_borrow().is_ok_and(|store| {
            store
                .entry(view, input)
                .is_some_and(|entry| store.entry_unopened(entry, head))
        })
    }

    /// Whether `input`'s lookup under `view` finished and found no pull
    /// request, unlike one not looked up yet or whose lookup failed.
    pub fn found_none(&self, view: &View, input: &Input) -> bool {
        self.store.try_borrow().is_ok_and(|store| {
            store
                .entry(view, input)
                .is_some_and(|entry| entry.message.is_none() && store.value(entry).is_none())
        })
    }

    /// Whether the store still holds an answer under `view` for each of
    /// `inputs`: one recorded earlier may have been evicted since.
    pub fn holds<'a>(&self, view: &View, mut inputs: impl Iterator<Item = &'a Input>) -> bool {
        self.store
            .try_borrow()
            .is_ok_and(|store| inputs.all(|input| store.answered(view, input).is_some()))
    }

    /// Pure cache read of one checkout's lookup, local checkouts included:
    /// `None` until it was looked up once, else its pull request (if any)
    /// and why its latest refresh failed (if it did).
    pub fn lookup(&self, input: &Input) -> Option<(Option<PullRequest>, Option<String>)> {
        let store = self.store.try_borrow().ok()?;
        store
            .entry(self.reading(), input)
            .map(|entry| (store.value(entry).cloned(), entry.message.clone()))
    }

    /// Pure cache read by lookup key, for the merged worktree cleanup.
    pub fn get(&self, input: &Input) -> Option<Ref<'_, PullRequest>> {
        self.peek_input(self.reading(), input)
    }

    /// Pure cache read: opening a menu cannot launch Git, HTTPS or daemon requests.
    pub fn present(&mut self, input: &Input, view: &mut Lookup, now: Instant) {
        view.clear();
        let Ok(mut store) = self.store.try_borrow_mut() else {
            view.loading = true;
            return;
        };
        if let Some(entry) = store.entry_mut(self.reading(), input) {
            entry.used = now;
        }
        if let Some(entry) = store.entry(self.reading(), input) {
            view.value = store.value(entry).cloned();
            view.message = entry.message.clone();
            view.checked = Some(entry.checked);
        } else if let Some((until, reason)) = self
            .token
            .as_ref()
            .and_then(|token| pause(&store, token, now))
        {
            view.message = Some(paused(until - now, reason, Local::now()));
        } else {
            view.loading = true;
        }
        // A stale value stays visible, but the reason it is stale must too.
        if view.value.is_some()
            && let Some(message) = view.message.take()
        {
            view.message = Some(format!(
                "Refresh unavailable, showing the last result. {message}"
            ));
        }
    }
}

/// While every account of `tokens` is paused, when the first resumes and why
/// it stopped. One healthy account keeps the set asking.
fn pause<'a>(
    store: &'a Store,
    tokens: &crate::Tokens,
    now: Instant,
) -> Option<(Instant, Option<&'a str>)> {
    tokens
        .logins()
        .map(|login| store.pause(login, now))
        .collect::<Option<Vec<_>>>()?
        .into_iter()
        .min_by_key(|(until, _)| *until)
}

/// Why GitHub requests are paused and the local minute they resume, rounded
/// up so the shown time is never early.
pub(super) fn paused(wait: Duration, reason: Option<&str>, now: DateTime<Local>) -> String {
    let resume = TimeDelta::from_std(wait)
        .ok()
        .and_then(|wait| now.checked_add_signed(wait))
        .map(|at| at.duration_round_up(TimeDelta::minutes(1)).unwrap_or(at));
    let when = resume.map_or("later".to_owned(), |at| {
        format!("at {}", at.format("%H:%M"))
    });
    match reason {
        Some(reason) => format!("{reason} GitHub requests paused; retrying {when}."),
        None => format!(
            "GitHub requests paused after an authentication or rate-limit error; retrying {when}."
        ),
    }
}
