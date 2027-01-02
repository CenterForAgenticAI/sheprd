//! What every window's PR cache shares: the answers, each account's pause,
//! the repositories GitHub would not show, and the lookups some window has in
//! flight. Two windows showing the same checkouts then ask GitHub once, and a
//! rate limit one window hit pauses the others. Bounded like a single cache.

use crate::pull_request::{Input, MergeState, Origin, PullRequest, State};
use std::{
    collections::BTreeSet,
    time::{Duration, Instant},
};

pub(super) const CACHE_LIMIT: usize = 128;
/// Pull requests kept after no checkout points to them any more.
const RECENT_LIMIT: usize = 32;
/// How long one of those still answers [`Store::by_url`] after it was read.
const RECENT_FOR: Duration = Duration::from_secs(30 * 60);
/// Pull requests kept that were read by address (see [`Store::read`]).
const READ_LIMIT: usize = 64;
/// How long a read by address, which its reader repeats about every
/// minute while it shows the pull request, still beats a fresher report.
const READ_FRESH: Duration = Duration::from_secs(5 * 60);
/// How late a lookup's next read may be before its answer stops counting
/// as live: a slow request, a busy worker, or a window coming to the front.
const OVERDUE_GRACE: Duration = Duration::from_secs(120);

/// The least time between two reads of one checkout that nudges ask for.
pub(super) const NUDGE_FLOOR: Duration = Duration::from_secs(10);

/// Whose lookups an entry is: the device the checkout is on and the GitHub
/// account that read it. A window refreshes only its selected device's view,
/// and each device's rows show their own view's answers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct View {
    pub origin: Origin,
    /// The account set's key, as [`crate::Tokens::key`] gives it.
    pub login: String,
}

/// What a checkout lookup resolved to: either no pull request, a reference to
/// the single canonical [`StoredPullRequest`] in [`Store::pull_requests`], or
/// an inline value when a synthetic fixture has an empty URL.
pub(super) enum EntryValue {
    None,
    Url(String),
    Inline(Box<PullRequest>),
}

/// One pull request's latest state for a `(view, branch, canonical_url)`,
/// stored once so every checkout entry for that branch resolving to the same
/// pull request reads the same status.
pub(super) struct StoredPullRequest {
    pub(super) view: View,
    pub(super) branch: String,
    pub(super) url: String,
    pub(super) value: PullRequest,
    started: Instant,
    pub(super) checked: Instant,
    /// Another device reported it rather than a lookup here reading GitHub:
    /// it carries no checks or reviews (see [`super::reported`]).
    pub(super) reported: bool,
}

/// The most recently read of `list` at the canonical address `key`.
fn freshest<'a>(
    list: impl IntoIterator<Item = &'a StoredPullRequest>,
    key: &str,
) -> Option<&'a StoredPullRequest> {
    list.into_iter()
        .filter(|stored| stored.url == key)
        .max_by_key(|stored| stored.checked)
}

/// When an entry that no lookup moved is overdue: its next read, stretched
/// as an idle window stretches it, plus the time a read may take.
fn overdue(entry: &Entry) -> Instant {
    entry.checked
        + entry.due.saturating_duration_since(entry.checked) * super::cache::IDLE_STRETCH
        + OVERDUE_GRACE
}

fn canonical_url(url: &str) -> Option<String> {
    (!url.is_empty()).then(|| url.to_ascii_lowercase())
}

pub(super) struct Entry {
    pub(super) view: View,
    pub(super) input: Input,
    /// The `owner/name` its pull requests are in, as the last lookup that
    /// could tell found it.
    pub(super) repository: Option<String>,
    /// The account the worker selected for the last lookup.
    pub(super) account: Option<String>,
    pub(super) value: EntryValue,
    pub(super) message: Option<String>,
    pub(super) checked: Instant,
    pub(super) due: Instant,
    pub(super) used: Instant,
    /// Asked for explicitly, so an idle window does not stretch its wait.
    pub(super) urgent: bool,
}

/// A repository GitHub would not show this credential, paused as a whole so
/// its branches do not each ask on their own backoff.
pub(super) struct HiddenRepository {
    pub(super) view: View,
    pub(super) repo_key: String,
    pub(super) until: Instant,
    pub(super) message: String,
}

/// An account GitHub refused, until when, and the failure that paused it.
#[derive(Clone)]
pub(super) struct Pause {
    pub(super) login: String,
    pub(super) until: Instant,
    pub(super) reason: Option<String>,
    pub(super) rate_limited: bool,
}

#[derive(Default)]
pub struct Store {
    confirmed: std::collections::VecDeque<String>,
    merge_revision: u64,
    /// Unlike a merge, draft status is reversible. Only reads that were
    /// already in flight when the write succeeded need correcting.
    draft_writes: std::collections::VecDeque<DraftWrite>,
    pub(super) entries: Vec<Entry>,
    /// The view this computer's own lookups answer under, by the reported
    /// view they fill in for: a device's report may leave checkouts out
    /// that an account here can read. Replaced as accounts change, so a
    /// signed-out account's answers stop showing.
    behind: Vec<(View, View)>,
    pub(super) pull_requests: Vec<StoredPullRequest>,
    /// Pull requests no checkout points to any more, such as one whose entry
    /// a full cache evicted, kept so a reader by address (a chat's rail)
    /// shows the last answer until a lookup gives a new one rather than
    /// blinking out meanwhile. Bounded by [`RECENT_LIMIT`].
    pub(super) recent: Vec<StoredPullRequest>,
    /// Pull requests read from GitHub by address, such as a chat's rail
    /// reads one no lookup here refreshes (a spawned agent's, or one only
    /// another device reports). Kept here rather than beside the rail so
    /// [`Self::by_url`] and every checkout at the same address answer
    /// alike. Bounded by [`READ_LIMIT`].
    pub(super) read: Vec<StoredPullRequest>,
    pub(super) hidden: Vec<HiddenRepository>,
    pub(super) pauses: Vec<Pause>,
    /// Checkouts some window is asking about, so another does not ask too.
    pub(super) asking: Vec<(View, Input)>,
    /// Those of `asking` a nudge came for meanwhile: their answer may be
    /// from before the change, so they are asked once more.
    again: Vec<(View, Input)>,
    /// Repositories (`owner/name`, lowercase) whose changes nudges report
    /// now, so their lookups wait longer.
    covered: BTreeSet<String>,
    /// The last nudge taken, as every window passes on each.
    nudged: u64,
    /// Counts every change a window could show, so each window redraws
    /// when another one records an answer, a pause, or a lookup.
    pub(super) revision: u64,
}

struct DraftWrite {
    url: String,
    number: u64,
    at: Instant,
    draft: bool,
    head: String,
    status: MergeState,
}

impl DraftWrite {
    // A stack repeats the status of each PR, including the PR being viewed.
    // Draft status follows the PR, but mergeability belongs to one commit.
    fn apply(&self, pr: &mut PullRequest, current: Option<&PullRequest>) -> bool {
        let Some((repo, _)) = self.url.rsplit_once('/') else {
            return false;
        };
        if !pr
            .url
            .rsplit_once('/')
            .is_some_and(|(other, _)| repo.eq_ignore_ascii_case(other))
        {
            return false;
        }
        let (draft, head, status) = match current {
            Some(latest) => (
                latest.is_draft,
                latest.head_ref_oid.as_str(),
                latest.merge_state_status,
            ),
            None => (self.draft, self.head.as_str(), self.status),
        };
        let mut touched = false;
        if pr.number == self.number && pr.state == State::Open {
            pr.is_draft = draft;
            if pr.head_ref_oid == head {
                pr.merge_state_status = status;
            }
            touched = true;
        }
        if let Some(stack) = &mut pr.stack
            && let Some(layer) = stack
                .layers
                .iter_mut()
                .find(|layer| layer.number == self.number && layer.state == State::Open)
        {
            layer.is_draft = draft;
            if layer.head_oid == head {
                layer.merge = status;
            }
            touched = true;
        }
        touched
    }
}

impl Store {
    fn at_url_mut<'a>(&'a mut self, key: &'a str) -> impl Iterator<Item = &'a mut PullRequest> {
        self.pull_requests
            .iter_mut()
            .chain(&mut self.recent)
            .chain(&mut self.read)
            .filter(move |stored| stored.url == key)
            .map(|stored| &mut stored.value)
    }

    /// Confirmed writes also cover PRs opened by URL without a checkout.
    pub fn mark_merged(&mut self, url: &str) {
        let Some(key) = canonical_url(url) else {
            return;
        };
        if self.confirmed.contains(&key) {
            return;
        }
        super::shared::invalidate_pull(url);
        if self.confirmed.len() == CACHE_LIMIT {
            self.confirmed.pop_front();
        }
        for pr in self.at_url_mut(&key) {
            pr.state = State::Merged;
            pr.is_in_merge_queue = false;
        }
        self.confirmed.push_back(key);
        self.merge_revision = self.merge_revision.wrapping_add(1);
        self.changed();
    }

    /// Change the shared answers in place, without renewing the freshness
    /// of unrelated fields or bringing an evicted pull request back.
    pub fn mark_draft(
        &mut self,
        target: &crate::pr_actions::Target,
        draft: bool,
        status: MergeState,
        now: Instant,
    ) {
        super::shared::invalidate_pull(&target.url);
        let write = DraftWrite {
            url: target.url.to_ascii_lowercase(),
            number: target.number,
            at: now,
            draft,
            head: target.head().to_owned(),
            status,
        };
        let mut found = false;
        for stored in self
            .pull_requests
            .iter_mut()
            .chain(&mut self.recent)
            .chain(&mut self.read)
        {
            found |= write.apply(&mut stored.value, None);
        }
        if !found {
            return;
        }
        self.draft_writes.retain(|old| old.url != write.url);
        if self.draft_writes.len() == CACHE_LIMIT {
            self.draft_writes.pop_front();
        }
        self.draft_writes.push_back(write);
        self.changed();
    }

    /// Compare dispatch times, not completion times. Device reports have no
    /// checks and must never displace an authoritative read this way.
    fn newer_read(&self, url: &str, started: Instant) -> Option<&StoredPullRequest> {
        self.pull_requests
            .iter()
            .chain(&self.read)
            .chain(&self.recent)
            .filter(|s| !s.reported && s.started > started && s.url.eq_ignore_ascii_case(url))
            .max_by_key(|s| s.started)
    }

    /// A preflight racing a draft change cannot authorize a merge, even
    /// when the changed PR appears only as a lower layer of this stack.
    pub(super) fn reconcile_draft(&self, pr: &mut PullRequest, started: Instant) -> bool {
        let mut clean = true;
        for write in self
            .draft_writes
            .iter()
            .rev()
            .take_while(|write| write.at >= started)
        {
            let current = self.by_url(&write.url).filter(|pr| pr.state == State::Open);
            clean &= !write.apply(pr, current);
        }
        clean
    }

    /// Something changed at GitHub, which nudge number `seq` says: the
    /// checkouts it `concerns` are due now, or [`NUDGE_FLOOR`] after their
    /// last read. One whose last read failed keeps its wait, and a paused
    /// account's are asked only once it resumes.
    pub(super) fn nudge(
        &mut self,
        seq: u64,
        concerns: impl Fn(&Input, Option<&str>, Option<&PullRequest>) -> bool,
        now: Instant,
    ) {
        if seq <= self.nudged {
            return;
        }
        self.nudged = seq;
        let concerned = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| {
                entry.message.is_none()
                    && concerns(&entry.input, entry.repository.as_deref(), self.value(entry))
            })
            .map(|(index, _)| index)
            .collect::<Vec<_>>();
        for index in concerned {
            let Some(entry) = self.entries.get_mut(index) else {
                continue;
            };
            super::shared::invalidate_checkout(&entry.view.origin, &entry.input);
            let key = (entry.view.clone(), entry.input.clone());
            if self.asking.contains(&key) {
                if !self.again.contains(&key) {
                    self.again.push(key);
                }
                continue;
            }
            entry.due = entry.due.min(now.max(entry.checked + NUDGE_FLOOR));
            entry.urgent = true;
        }
    }

    /// Sets the repositories (`owner/name`, lowercase) nudges report on now.
    pub(super) fn cover(&mut self, repos: &BTreeSet<String>) {
        if self.covered != *repos {
            self.covered.clone_from(repos);
        }
    }

    /// Whether nudges say when `entry` changes. Not while GitHub had yet to
    /// work out whether its pull request can merge or a commit status is to
    /// come, which deliveries may not report, nor after a failure, whose own wait stands.
    pub(super) fn covers(&self, entry: &Entry) -> bool {
        entry.message.is_none()
            && entry
                .repository
                .as_ref()
                .is_some_and(|repo| self.covered.contains(&repo.to_ascii_lowercase()))
            && self.value(entry).is_none_or(|pr| {
                pr.merge_state_status != MergeState::Unknown
                    && !pr.awaits_status()
                    && !pr.lacks_layers()
            })
    }

    /// The pull requests held now, once each, as [`Self::by_url`] gives them.
    pub fn each(&self) -> impl Iterator<Item = &PullRequest> {
        let mut seen = std::collections::HashSet::new();
        self.pull_requests
            .iter()
            .chain(&self.read)
            .filter(move |stored| seen.insert(stored.url.as_str()))
            .filter_map(|stored| self.by_url(&stored.url))
    }

    /// [`Self::each`] as a reader of their descriptions needs them.
    pub(super) fn listed(&self) -> Vec<super::Listed> {
        self.each()
            .map(|pr| super::Listed {
                url: pr.url.clone(),
                updated_at: pr.updated_at.clone(),
                open: pr.state == State::Open,
            })
            .collect()
    }

    /// Changes with every change a window could show.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn merge_revision(&self) -> u64 {
        self.merge_revision
    }

    pub fn confirmed_merged(&self, url: &str) -> bool {
        self.confirmed
            .iter()
            .any(|key| key.eq_ignore_ascii_case(url))
    }

    pub(super) fn changed(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    /// `input`'s answer as `view` shows it: its own, else for a reported
    /// view what this computer's lookups found.
    pub(super) fn entry(&self, view: &View, input: &Input) -> Option<&Entry> {
        self.answered(view, input).or_else(|| {
            let (_, own) = self.behind.iter().find(|(reported, _)| reported == view)?;
            self.answered(own, input)
        })
    }

    /// Sets whose lookups fill in for `reported`; none with no account.
    pub(super) fn stand_behind(&mut self, reported: &View, own: Option<View>) -> bool {
        let known = self.behind.iter().position(|(view, _)| view == reported);
        match (known, own) {
            (Some(index), Some(own)) if self.behind[index].1 == own => return false,
            (Some(index), Some(own)) => self.behind[index].1 = own,
            (Some(index), None) => {
                self.behind.remove(index);
            }
            (None, Some(own)) => self.behind.push((reported.clone(), own)),
            (None, None) => return false,
        }
        self.changed();
        true
    }

    /// `input`'s answer under exactly `view`.
    pub(super) fn answered(&self, view: &View, input: &Input) -> Option<&Entry> {
        self.entries
            .iter()
            .find(|entry| &entry.view == view && &entry.input == input)
    }

    pub(super) fn entry_mut(&mut self, view: &View, input: &Input) -> Option<&mut Entry> {
        self.entries
            .iter_mut()
            .find(|entry| &entry.view == view && &entry.input == input)
    }

    /// Resolves an entry's pull request the way [`Self::by_url`] resolves
    /// its address, so a checkout's row and anything showing the same pull
    /// request by address (a chat's rail) never tell it apart.
    pub(super) fn value<'a>(&'a self, entry: &'a Entry) -> Option<&'a PullRequest> {
        match &entry.value {
            EntryValue::None => None,
            EntryValue::Url(url) => self.by_url(url).or_else(|| {
                self.pull_requests
                    .iter()
                    .find(|stored| {
                        stored.view == entry.view
                            && stored.branch == entry.input.branch
                            && stored.url == *url
                    })
                    .map(|stored| &stored.value)
            }),
            EntryValue::Inline(pr) => Some(pr.as_ref()),
        }
    }

    /// The one answer for the pull request at `url`, whoever asks: the
    /// freshest cached or read by address across views, else the last one
    /// dropped within [`RECENT_FOR`]. A lookup still refreshing here, or a
    /// read by address within [`READ_FRESH`], beats a fresher report of an
    /// open pull request, whose checks a report leaves out, but not one
    /// saying it merged or closed.
    pub(super) fn by_url(&self, url: &str) -> Option<&PullRequest> {
        self.by_url_at(url, Instant::now())
    }

    pub(super) fn by_url_at(&self, url: &str, now: Instant) -> Option<&PullRequest> {
        let key = canonical_url(url)?;
        let newest = freshest(self.pull_requests.iter().chain(&self.read), &key);
        let refreshing = self
            .pull_requests
            .iter()
            .filter(|stored| self.refreshing(stored, now));
        let read_fresh = self
            .read
            .iter()
            .filter(|stored| now.saturating_duration_since(stored.checked) < READ_FRESH);
        let read = freshest(refreshing.chain(read_fresh), &key);
        let chosen = match (newest, read) {
            (Some(newest), Some(read))
                if newest.reported
                    && !matches!(newest.value.state, State::Merged | State::Closed) =>
            {
                Some(read)
            }
            _ => newest,
        };
        chosen
            .or_else(|| {
                freshest(&self.recent, &key)
                    .filter(|stored| now.saturating_duration_since(stored.checked) < RECENT_FOR)
            })
            .map(|stored| &stored.value)
    }

    /// Whether a checkout's lookup here holds the pull request at `url` and
    /// still refreshes it, read from GitHub with its checks, rather than
    /// only [`Self::recent`] remembering it, another device reporting how it
    /// stands, or a lookup no window asks any more remembering it.
    pub(super) fn live_by_url(&self, url: &str) -> bool {
        self.live_by_url_at(url, Instant::now())
    }

    pub(super) fn live_by_url_at(&self, url: &str, now: Instant) -> bool {
        canonical_url(url).is_some_and(|key| {
            self.pull_requests
                .iter()
                .any(|stored| stored.url == key && self.refreshing(stored, now))
        })
    }

    /// Keeps what a read of `pr` by its address found, for
    /// [`Self::by_url`] and the checkouts at that address.
    pub(super) fn record_read(
        &mut self,
        mut pr: PullRequest,
        started: Instant,
        now: Instant,
    ) -> bool {
        if self.newer_read(&pr.url, started).is_some() {
            return false;
        }
        let current = self.reconcile_draft(&mut pr, started);
        let Some(url) = canonical_url(&pr.url) else {
            return false;
        };
        self.settle(&url, &mut pr);
        if let Some(stored) = self.read.iter_mut().find(|stored| stored.url == url) {
            stored.value = pr;
            stored.started = started;
            stored.checked = now;
        } else {
            if self.read.len() >= READ_LIMIT
                && let Some(oldest) = self
                    .read
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, stored)| stored.checked)
                    .map(|(index, _)| index)
            {
                self.read.remove(oldest);
            }
            self.read.push(StoredPullRequest {
                view: View::default(),
                branch: pr.head_ref_name.clone(),
                url,
                value: pr,
                started,
                checked: now,
                reported: false,
            });
        }
        self.changed();
        current
    }

    /// A read started before a merge can arrive afterwards. A merged PR
    /// cannot reopen, but a new PR on this branch has a different URL.
    fn settle(&self, url: &str, pr: &mut PullRequest) {
        if self.confirmed.iter().any(|key| key == url) {
            pr.state = State::Merged;
            pr.is_in_merge_queue = false;
        }
    }

    /// Whether `stored` is a lookup's own read that some entry still keeps
    /// on schedule at `now`: one no window asks any more, such as a view a
    /// window left for its device's reports, stops counting once its next
    /// read is overdue even for an idle window.
    fn refreshing(&self, stored: &StoredPullRequest, now: Instant) -> bool {
        !stored.reported
            && self.entries.iter().any(|entry| {
                entry.view == stored.view
                    && entry.input.branch == stored.branch
                    && matches!(&entry.value, EntryValue::Url(url) if *url == stored.url)
                    && now <= overdue(entry)
            })
    }

    /// Marks `view`'s stored pull requests as another device's report.
    pub(super) fn mark_reported(&mut self, view: &View) {
        for stored in self
            .pull_requests
            .iter_mut()
            .filter(|stored| stored.view == *view)
        {
            stored.reported = true;
        }
    }

    /// Whether a branch ending at `head` has work no pull request carries.
    /// Only a settled answer says so: no entry yet, or a failed lookup (which
    /// is every checkout not on GitHub), must not suggest opening one. A
    /// merged or closed pull request carries its own head, and a branch that
    /// moved past it needs a new one; an open one receives what is pushed.
    pub(super) fn entry_unopened(&self, entry: &Entry, head: &str) -> bool {
        entry.message.is_none()
            && self.value(entry).is_none_or(|pr| {
                pr.state != State::Open && !pr.head_ref_oid.is_empty() && pr.head_ref_oid != head
            })
    }

    fn store_value(
        &mut self,
        view: &View,
        branch: &str,
        pr: Option<PullRequest>,
        started: Instant,
        now: Instant,
    ) -> EntryValue {
        let Some(mut pr) = pr else {
            return EntryValue::None;
        };
        let Some(url) = canonical_url(&pr.url) else {
            return EntryValue::Inline(Box::new(pr));
        };
        // Keep the checkout pointing at the PR even if its first lookup
        // lost a race to a read by address. Preserve the winner's timestamps.
        let (started, checked) = match self.newer_read(&url, started) {
            Some(newer) => {
                pr = newer.value.clone();
                (newer.started, newer.checked)
            }
            None => (started, now),
        };
        self.settle(&url, &mut pr);
        self.recent.retain(|recent| recent.url != url);
        if let Some(stored) = self
            .pull_requests
            .iter_mut()
            .find(|stored| stored.view == *view && stored.branch == branch && stored.url == url)
        {
            pr.keep_layers(&stored.value);
            stored.value = pr;
            stored.started = started;
            stored.checked = checked;
            stored.reported = false;
        } else {
            self.pull_requests.push(StoredPullRequest {
                view: view.clone(),
                branch: branch.to_owned(),
                url: url.clone(),
                value: pr,
                started,
                checked,
                reported: false,
            });
        }
        EntryValue::Url(url)
    }

    /// Drops pull requests no checkout entry still points to, keeping
    /// `pull_requests` bounded by `entries.len() <= CACHE_LIMIT`.
    /// What is dropped moves to `recent`, the oldest of which make room.
    pub(super) fn prune_pull_requests(&mut self) {
        let entries = &self.entries;
        let (kept, dropped): (Vec<_>, Vec<_>) = std::mem::take(&mut self.pull_requests)
            .into_iter()
            .partition(|stored| {
                entries.iter().any(|entry| {
                    entry.view == stored.view
                        && entry.input.branch == stored.branch
                        && matches!(&entry.value, EntryValue::Url(url) if *url == stored.url)
                })
            });
        self.pull_requests = kept;
        for stored in dropped {
            // Another checkout may still point to the same address.
            if self.pull_requests.iter().any(|kept| kept.url == stored.url) {
                continue;
            }
            self.recent.retain(|recent| recent.url != stored.url);
            if self.recent.len() >= RECENT_LIMIT
                && let Some(oldest) = self
                    .recent
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, recent)| recent.checked)
                    .map(|(index, _)| index)
            {
                self.recent.remove(oldest);
            }
            self.recent.push(stored);
        }
    }

    pub(super) fn asking(&self, view: &View, input: &Input) -> bool {
        self.asking
            .iter()
            .any(|(asked, asking)| asked == view && asking == input)
    }

    pub(super) fn release(&mut self, view: &View, inputs: &[Input]) {
        let before = self.asking.len();
        self.asking
            .retain(|(asked, input)| asked != view || !inputs.contains(input));
        // Suspending runs every tick while disconnected: only a real change
        // redraws the windows.
        if self.asking.len() != before {
            self.changed();
        }
    }

    /// When `login`'s requests resume and why they stopped, while paused.
    pub(super) fn pause(&self, login: &str, now: Instant) -> Option<(Instant, Option<&str>)> {
        self.pauses
            .iter()
            .find(|pause| pause.login == login && now < pause.until)
            .map(|pause| (pause.until, pause.reason.as_deref()))
    }

    pub(super) fn set_pause(&mut self, login: &str, until: Instant, error: Option<&crate::Error>) {
        self.changed();
        self.pauses.retain(|pause| pause.login != login);
        if self.pauses.len() == CACHE_LIMIT {
            self.pauses.remove(0);
        }
        self.pauses.push(Pause {
            login: login.to_owned(),
            until,
            reason: error.map(ToString::to_string),
            rate_limited: matches!(error, Some(crate::Error::RateLimit { .. })),
        });
    }

    /// Forgets an account set's answers and its accounts' pauses, for
    /// signing it out.
    pub(super) fn forget<'a>(&mut self, login: &str, accounts: impl IntoIterator<Item = &'a str>) {
        let accounts: Vec<&str> = accounts.into_iter().collect();
        let before = (
            self.entries.len(),
            self.hidden.len(),
            self.pauses.len(),
            self.asking.len(),
            self.read.len(),
        );
        if !login.is_empty() && !self.confirmed.is_empty() {
            self.confirmed.clear();
            self.merge_revision = self.merge_revision.wrapping_add(1);
        }
        // Reads by address name no account, so signing out of any one
        // forgets them all; the rail reads what it still shows again.
        if !login.is_empty() {
            self.read.clear();
            self.draft_writes.clear();
        }
        self.entries.retain(|entry| entry.view.login != login);
        self.prune_pull_requests();
        self.recent.retain(|recent| recent.view.login != login);
        self.hidden.retain(|hidden| hidden.view.login != login);
        self.pauses
            .retain(|pause| !accounts.contains(&pause.login.as_str()));
        self.asking.retain(|(view, _)| view.login != login);
        // Clearing runs every tick while signed out, like `release`.
        let after = (
            self.entries.len(),
            self.hidden.len(),
            self.pauses.len(),
            self.asking.len(),
            self.read.len(),
        );
        if after != before {
            self.changed();
        }
    }

    /// Stores a finished (or skipped) lookup. `value` is `None` to keep the
    /// visible one, as a failure does. A new entry in a full cache evicts the
    /// least recently used one that is due, else the least recently used, so
    /// the store never outgrows [`CACHE_LIMIT`].
    pub(super) fn record(
        &mut self,
        view: &View,
        input: Input,
        value: Option<Option<PullRequest>>,
        message: Option<String>,
        (now, due): (Instant, Instant),
    ) {
        self.record_at(view, input, value, message, (now, now, due));
    }

    pub(super) fn record_at(
        &mut self,
        view: &View,
        input: Input,
        value: Option<Option<PullRequest>>,
        message: Option<String>,
        (started, now, due): (Instant, Instant, Instant),
    ) {
        self.changed();
        let waiting = self.again.len();
        self.again
            .retain(|(asked, again)| asked != view || *again != input);
        // After a failure its own wait stands.
        let again = waiting != self.again.len() && message.is_none();
        let due = if again { now + NUDGE_FLOOR } else { due };
        let new_value =
            value.map(|value| self.store_value(view, &input.branch, value, started, now));
        if let Some(entry) = self.entry_mut(view, &input) {
            let replaced = new_value.is_some();
            if let Some(new_value) = new_value {
                entry.value = new_value;
            }
            entry.message = message;
            entry.checked = now;
            entry.due = due;
            entry.urgent = again;
            if replaced {
                self.prune_pull_requests();
            }
            return;
        }
        let mut evicted = false;
        if self.entries.len() >= CACHE_LIMIT {
            let least_used = |due_only: bool| {
                self.entries
                    .iter()
                    .enumerate()
                    .filter(|(_, e)| !due_only || now >= e.due)
                    .min_by_key(|(_, e)| e.used)
                    .map(|(index, _)| index)
            };
            if let Some(index) = least_used(true).or_else(|| least_used(false)) {
                self.entries.remove(index);
                evicted = true;
            }
        }
        self.entries.push(Entry {
            view: view.clone(),
            input,
            repository: None,
            account: None,
            value: new_value.unwrap_or(EntryValue::None),
            message,
            checked: now,
            due,
            used: now,
            urgent: false,
        });
        if evicted {
            self.prune_pull_requests();
        }
    }

    /// Holds a checkout whose account is paused until `until`, saying why,
    /// without marking it checked: its visible answer stays as it was.
    pub(super) fn hold(
        &mut self,
        view: &View,
        input: Input,
        message: String,
        (now, until): (Instant, Instant),
    ) {
        match self.entry_mut(view, &input) {
            Some(entry) => {
                entry.message = Some(message);
                entry.due = entry.due.max(until);
                entry.urgent = false;
                self.changed();
            }
            None => self.record(view, input, None, Some(message), (now, until)),
        }
    }

    /// Pauses every branch of `repo_key` until `until`, and shows why on those
    /// already looked up, so none asks GitHub again on its own backoff.
    pub(super) fn hide(
        &mut self,
        view: &View,
        (repository, repo_key): (String, String),
        message: String,
        until: Instant,
    ) {
        self.changed();
        tracing::info!(
            category = "github_pause",
            repository = repository.as_str(),
            seconds = until.saturating_duration_since(Instant::now()).as_secs(),
            "Pausing pull request lookups for a repository GitHub would not show"
        );
        for entry in &mut self.entries {
            if &entry.view == view && entry.input.repo_key.as_deref() == Some(repo_key.as_str()) {
                entry.message = Some(message.clone());
                entry.due = entry.due.max(until);
            }
        }
        self.hidden
            .retain(|hidden| &hidden.view != view || hidden.repo_key != repo_key);
        if self.hidden.len() == CACHE_LIMIT {
            self.hidden.remove(0);
        }
        self.hidden.push(HiddenRepository {
            view: view.clone(),
            repo_key,
            until,
            message,
        });
    }

    /// When `input`'s repository resumes and why it is paused, while it is.
    pub(super) fn hidden_for(
        &mut self,
        view: &View,
        input: &Input,
        now: Instant,
    ) -> Option<(Instant, String)> {
        self.hidden.retain(|hidden| now < hidden.until);
        let key = input.repo_key.as_deref()?;
        self.hidden
            .iter()
            .find(|hidden| &hidden.view == view && hidden.repo_key == key)
            .map(|hidden| (hidden.until, hidden.message.clone()))
    }

    /// Lifts the pause on `repo_key`, for asking about one of its branches.
    pub(super) fn unhide(&mut self, view: &View, repo_key: &str) {
        self.hidden
            .retain(|hidden| &hidden.view != view || hidden.repo_key != repo_key);
    }
}
