//! Pull requests a chat rail names that no checkout's lookup follows, such
//! as a spawned agent's or one an agent's button acts on, read by number in
//! the background so their CI, conditions, and merge buttons know their
//! state, and the Pull requests section colors each number by it. Read
//! from a window tick for on-screen chats only: at most [`MAX_IN_FLIGHT`] at
//! once, each again every [`EVERY`] while shown, or [`SETTLED`] once merged
//! or closed. What a read finds goes to the shared pull request store, so
//! the sidebar badge and the rail always show one status; this only
//! schedules the reads.

use crate::{
    SheprdWindow,
    chat::chats::ChatPane,
    github::{Server, ServerToken, Tokens},
    i18n::Localize,
    nudges::Pending,
    pr_actions::{self, Target},
    pull_request::{MergeState, PullRequest, State, Writes},
    window::Flash,
};
use gpui::Context;
use sheprd_chat_protocol::{
    RailAction, RailComponent, RailPanel,
    github_calls::{self, Pace},
    nudge::{self, Nudge},
};
use std::{
    cell::Ref,
    collections::{BTreeSet, HashMap},
    time::{Duration, Instant},
};

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;

/// How often a shown pull request is read again.
const EVERY: Duration = Duration::from_secs(60);
/// The same while nudges say when it changes. Shorter than the shared store
/// lets another device's report, which carries no checks, replace a read.
const COVERED: Duration = Duration::from_secs(4 * 60);
/// How often a merged or closed one, which rarely changes again, is read.
const SETTLED: Duration = Duration::from_secs(15 * 60);
/// How soon one the shared store dropped is read again: soon enough to
/// show its details back, slow enough that windows showing more pull
/// requests than the store keeps do not take turns evicting each other's.
const DROPPED: Duration = Duration::from_secs(15);
/// How long one that could not be read waits before it is tried again.
const RETRY: Duration = Duration::from_secs(120);
/// A peer is still reading GitHub. Rejoin the same lease after a short delay.
const REJOIN: Duration = Duration::from_secs(2);
/// Reads at once, across every chat and window.
const MAX_IN_FLIGHT: usize = 2;
/// Addresses whose last read is remembered; the oldest read goes first.
const MAX_KEPT: usize = 64;
/// Addresses one chat has read, newest pull requests first.
const MAX_PER_CHAT: usize = 16;
/// The chat's pull requests, newest first, whose CI the rail shows.
pub(crate) const CI_PULL_REQUESTS: usize = 4;

/// Windows share scheduled reads and retries only for the same account.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(super) struct Key {
    pub(super) url: String,
    account: String,
}

impl Key {
    pub(super) fn new(url: &str, account: &str) -> Self {
        Self {
            url: url.to_ascii_lowercase(),
            account: account.to_ascii_lowercase(),
        }
    }
}

/// When each was read, for every window.
#[derive(Default)]
pub(crate) struct RailPulls {
    read: HashMap<Key, Read>,
    in_flight: HashMap<Key, Pending>,
    /// Repositories nudges report on now.
    covered: BTreeSet<String>,
    /// The last nudge taken, as every window passes on each.
    nudged: u64,
}

#[derive(Clone, Copy)]
enum Status {
    Refreshing,
    Unavailable,
    Open,
    Settled,
}

struct Read {
    status: Status,
    /// The commit the last read that found it saw at its head, which a nudge
    /// may name it by.
    head: String,
    at: Instant,
    /// A nudge says it changed since the last read began.
    nudged: bool,
    /// GitHub had yet to work out whether it can merge, or a commit status
    /// was to come: nudges may not report either.
    undecided: bool,
}

impl RailPulls {
    /// Sets the repositories (`owner/name`, lowercase) nudges report on now.
    pub(crate) fn cover(&mut self, repos: &BTreeSet<String>) {
        if self.covered != *repos {
            self.covered.clone_from(repos);
        }
    }

    /// Whether `key` should be read at `now`. One a read found but the
    /// shared store no longer `answered` for, as after a sign-out or an
    /// eviction, is read again after [`DROPPED`] rather than its timer.
    fn due(&self, key: &Key, answered: bool, now: Instant) -> bool {
        self.due_at(key, answered, Pace::default(), now)
    }

    /// [`Self::due`] at the pace the allowance of the account that reads
    /// `key` lets its timer go.
    fn due_at(&self, key: &Key, answered: bool, pace: Pace, now: Instant) -> bool {
        if self.in_flight.contains_key(key)
            || self.in_flight.len() >= MAX_IN_FLIGHT
            || pace.refused.is_some()
        {
            return false;
        }
        self.read.get(key).is_none_or(|read| {
            let wait = match read.status {
                Status::Refreshing => REJOIN,
                Status::Unavailable => RETRY,
                _ if !answered => DROPPED,
                _ if read.nudged => nudge::FLOOR,
                Status::Settled => SETTLED.mul_f32(pace.stretch),
                Status::Open if !read.undecided && nudge::covers_pull(&self.covered, &key.url) => {
                    COVERED
                }
                Status::Open => EVERY.mul_f32(pace.stretch).min(COVERED),
            };
            now.saturating_duration_since(read.at) >= wait
        })
    }

    fn start(&mut self, key: &Key) {
        if let Some(read) = self.read.get_mut(key) {
            read.nudged = false;
        }
        self.in_flight.insert(key.clone(), Pending::default());
    }

    /// Reads the pull request nudge number `seq` is about again soon.
    pub(crate) fn nudge(&mut self, seq: u64, nudge: &Nudge) {
        if seq <= self.nudged {
            return;
        }
        self.nudged = seq;
        for (key, read) in &mut self.read {
            if nudge.about_pull(&key.url, &read.head) {
                sheprd_github::pull_request::shared::invalidate_pull(&key.url);
                read.nudged = true;
            }
        }
        // The first read has no cached head, and a refresh may return a new one.
        if !matches!(nudge.target(), nudge::Target::Branch(_)) {
            for pending in self.in_flight.values_mut() {
                pending.remember(nudge);
            }
        }
    }

    /// Notes that a read of `key` ended and what it `found`, which the
    /// caller keeps in the shared store. A failed read leaves what an
    /// earlier one found there, so it does not blink out.
    fn finish(&mut self, key: Key, found: Option<&PullRequest>, now: Instant) -> &mut Read {
        let head = found.map(|pr| pr.head_ref_oid.clone());
        let undecided = found
            .is_some_and(|pr| pr.merge_state_status == MergeState::Unknown || pr.awaits_status());
        let status = match found {
            None => Status::Unavailable,
            Some(pr) if matches!(pr.state, State::Merged | State::Closed) => Status::Settled,
            Some(_) => Status::Open,
        };
        let nudged = self.in_flight.remove(&key).is_some_and(|pending| {
            pending.any(|event| event.about_pull(&key.url, head.as_deref().unwrap_or_default()))
        });
        if nudged {
            sheprd_github::pull_request::shared::invalidate_pull(&key.url);
        }
        if !self.read.contains_key(&key)
            && self.read.len() >= MAX_KEPT
            && let Some(oldest) = self
                .read
                .iter()
                .min_by_key(|(_, read)| read.at)
                .map(|(key, _)| key.clone())
        {
            self.read.remove(&oldest);
        }
        let read = self.read.entry(key).or_insert_with(|| Read {
            status,
            head: String::new(),
            at: now,
            nudged: false,
            undecided,
        });
        read.nudged |= nudged;
        read.at = now;
        // A failed read waits to retry, so a dropped answer it cannot
        // restore is not asked for on every tick.
        read.status = status;
        read.undecided = undecided;
        if let Some(head) = head {
            read.head = head;
        }
        read
    }

    fn complete(
        &mut self,
        key: Key,
        result: sheprd_github::Result<Option<PullRequest>>,
        now: Instant,
    ) -> Option<PullRequest> {
        match result {
            Ok(found) => {
                self.finish(key, found.as_ref(), now);
                found
            }
            Err(sheprd_github::Error::PullRequest(
                sheprd_github::pull_request::Error::Refreshing,
            )) => {
                self.finish(key, None, now).status = Status::Refreshing;
                None
            }
            Err(error) => {
                tracing::debug!(%error, "Cannot read a rail pull request");
                self.finish(key, None, now);
                None
            }
        }
    }
}

/// The owner, repository, and number `url` names, when it is a GitHub pull
/// request.
pub(crate) fn parts(url: &str) -> Option<(String, String, u64)> {
    let pull = sheprd_chat_protocol::PullRequest::parse(url)?;
    let (owner, repo) = pull.repo.split_once('/')?;
    Some((owner.to_owned(), repo.to_owned(), pull.number))
}

/// Check the confirmed head directly before a merge, bypassing display caches.
pub(crate) fn read_for_merge(url: &str, token: &ServerToken) -> crate::Result<Option<PullRequest>> {
    let (owner, repo, number) = parts(url).ok_or(sheprd_github::Error::Status(404))?;
    Ok(sheprd_github::pull_request::live_by_number(
        &owner, &repo, number, token,
    )?)
}

/// Reads the pull request at `url` with `token`. Blocking.
fn read(url: &str, token: &ServerToken) -> sheprd_github::Result<Option<PullRequest>> {
    let (owner, repo, number) = parts(url).ok_or(sheprd_github::Error::Status(404))?;
    sheprd_github::pull_request::by_number(&owner, &repo, number, token, || false, &mut None)
}

/// The pull requests a panel's buttons act on or wait for.
fn panel_urls(panel: &RailPanel) -> impl Iterator<Item = &str> {
    panel.body.iter().flat_map(|component| {
        let buttons = match component {
            RailComponent::Actions { buttons } => buttons.as_slice(),
            _ => &[],
        };
        buttons.iter().flat_map(|button| {
            let merge = match &button.action {
                RailAction::MergePullRequest { url } => Some(url.as_str()),
                _ => None,
            };
            merge
                .into_iter()
                .chain(button.when.iter().map(|when| when.url()))
        })
    })
}

/// The pull requests `chat`'s rail shows state for: its newest ones, whose
/// CI shows, those its agents' buttons name, then older listed ones, whose
/// numbers the Pull requests section colors.
pub(crate) fn chat_urls(chat: &ChatPane) -> Vec<String> {
    let transcript = chat.session.transcript();
    let mut urls: Vec<String> = Vec::new();
    let listed = || {
        transcript
            .pull_requests
            .iter()
            .rev()
            .map(|pull| pull.url.as_str())
    };
    let named = transcript
        .rail_panels
        .iter()
        .chain(
            transcript
                .worktree_rail_panels
                .iter()
                .map(|shared| &shared.panel),
        )
        .flat_map(panel_urls);
    let older = listed().skip(CI_PULL_REQUESTS);
    for url in listed().take(CI_PULL_REQUESTS).chain(named).chain(older) {
        if urls.len() == MAX_PER_CHAT {
            break;
        }
        if !urls.iter().any(|known| known.eq_ignore_ascii_case(url)) {
            urls.push(url.to_owned());
        }
    }
    urls
}

impl SheprdWindow {
    /// The pull request at `url` as the rail shows it: the shared store's
    /// one answer, which the sidebar's badge for the same pull request
    /// gives too.
    pub(crate) fn rail_pull_request(&self, url: &str) -> Option<Ref<'_, PullRequest>> {
        self.menu.pr_cache.by_url(url)
    }

    /// The button names a destination. Never invert a newer status if the
    /// cache changed between drawing the row and receiving the click.
    pub(crate) fn set_rail_draft(&mut self, url: &str, draft: bool, cx: &mut Context<Self>) {
        let Some(target) = self
            .rail_pull_request(url)
            .filter(|pr| pr.is_draft != draft)
            .map(|pr| Target::try_from(&*pr))
        else {
            return;
        };
        let Ok(target) = target else {
            self.show_flash(Flash::warning(pr_actions::Error::Target.localize()), cx);
            return;
        };
        let Some(token) = self
            .pr_tokens()
            .and_then(|tokens| tokens.for_owner(&target.server, &target.owner).cloned())
        else {
            self.show_flash(
                Flash::warning(sheprd_github::Error::Authentication.localize()),
                cx,
            );
            return;
        };
        let Ok(reservation) = Writes::of(cx).borrow_mut().draft(&target) else {
            self.show_flash(Flash::warning(pr_actions::Error::Busy.localize()), cx);
            return;
        };
        let store = self.menu.pr_cache.shared_store();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let (target, result) = cx
                .background_executor()
                .spawn(async move {
                    let result = target.set_draft(draft, &token);
                    (target, result)
                })
                .await;
            drop(reservation);
            if let Ok(status) = &result {
                store
                    .borrow_mut()
                    .mark_draft(&target, draft, *status, Instant::now());
            }
            let _ = this.update(cx, |this, cx| {
                if let Err(error) = result {
                    this.show_flash(Flash::warning(error.localize()), cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// A login name can be reused after sign-out. Compare token allocations
    /// before publishing any result, including a merge preflight.
    pub(super) fn rail_account_current(&self, requested: &Tokens) -> bool {
        self.pr_tokens().is_some_and(|now| now.same(requested))
    }

    fn finish_rail_read(
        &mut self,
        key: Key,
        result: sheprd_github::Result<Option<PullRequest>>,
        started: Instant,
        requested: &Tokens,
    ) {
        let mut reads = self.rail_pulls.borrow_mut();
        if !self.rail_account_current(requested) {
            reads.in_flight.remove(&key);
            reads.read.remove(&key);
            return;
        }
        let now = Instant::now();
        if let Some(pr) = reads.complete(key, result, now) {
            self.menu.pr_cache.record_read(pr, started, now);
        }
    }

    /// Starts reading the pull requests `pane_id`'s rail shows state for
    /// that no checkout's lookup holds and that are due.
    pub(crate) fn poll_chat_rail_pulls(&mut self, pane_id: &str, cx: &mut Context<Self>) {
        let Some(chat) = self.chats.pane(pane_id).filter(|chat| chat.rail) else {
            return;
        };
        let now = Instant::now();
        // Built once, and only when something may be read.
        let mut tokens = None;
        for url in chat_urls(chat) {
            if self.menu.pr_cache.has_live(&url) {
                continue;
            }
            let Some((owner, ..)) = parts(&url) else {
                continue;
            };
            let Some(tokens) = tokens.get_or_insert_with(|| self.pr_tokens()).as_ref() else {
                return;
            };
            let Some((token, account)) = tokens.reader(&Server::GitHub, &owner) else {
                continue;
            };
            let key = Key::new(&url, account);
            let answered = self.menu.pr_cache.by_url(&url).is_some();
            if !self.rail_pulls.borrow().due(&key, answered, now) {
                continue;
            }
            let pace = github_calls::glance(Some(account));
            if !self.rail_pulls.borrow().due_at(&key, answered, pace, now) {
                continue;
            }
            let token = token.clone();
            let requested = tokens.clone();
            let reads = self.rail_pulls.clone();
            reads.borrow_mut().start(&key);
            cx.spawn(async move |this, cx| {
                let result = cx
                    .background_executor()
                    .spawn(async move { read(&url, &token) })
                    .await;
                if this.upgrade().is_none() {
                    // Its window closed: another may read it.
                    reads.borrow_mut().in_flight.remove(&key);
                    return;
                }
                let _ = this.update(cx, |this, cx| {
                    this.finish_rail_read(key, result, now, &requested);
                    cx.notify();
                });
            })
            .detach();
        }
    }
}
