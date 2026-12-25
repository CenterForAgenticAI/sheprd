//! Pull requests a chat rail names that no checkout's lookup follows, such
//! as a spawned agent's or one an agent's button acts on, read by number in
//! the background so their CI, conditions, and merge buttons know their
//! state, and the Pull requests section colors each number by it. Read
//! from a window tick for on-screen chats only: at most [`MAX_IN_FLIGHT`] at
//! once, each again every [`EVERY`] while shown, or [`SETTLED`] once merged
//! or closed, and [`MAX_KEPT`] kept. A checkout's own lookup, which refreshes on its own,
//! wins over these.

use crate::{
    SheprdWindow,
    chat::chats::ChatPane,
    github::{Server, ServerToken},
    pull_request::{PullRequest, State},
};
use gpui::Context;
use sheprd_chat_protocol::{
    RailAction, RailComponent, RailPanel,
    nudge::{self, Nudge},
};
use std::{
    cell::Ref,
    collections::{HashMap, HashSet},
    ops::Deref,
    time::{Duration, Instant},
};

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;

/// How often a shown pull request is read again.
const EVERY: Duration = Duration::from_secs(60);
/// How often a merged or closed one, which rarely changes again, is read.
const SETTLED: Duration = Duration::from_secs(15 * 60);
/// How long one that could not be read waits before it is tried again.
const RETRY: Duration = Duration::from_secs(120);
/// Reads at once, across every chat.
const MAX_IN_FLIGHT: usize = 2;
/// Pull requests kept; the oldest read goes first.
const MAX_KEPT: usize = 64;
/// Addresses one chat has read, newest pull requests first.
const MAX_PER_CHAT: usize = 16;
/// The chat's pull requests, newest first, whose CI the rail shows.
pub(crate) const CI_PULL_REQUESTS: usize = 4;

#[derive(Default)]
pub(crate) struct RailPulls {
    read: HashMap<String, Read>,
    in_flight: HashSet<String>,
}

struct Read {
    /// `None` when it could not be read or GitHub has no such pull request.
    pr: Option<PullRequest>,
    at: Instant,
    /// The last read found nothing, so its wait stands whatever is nudged.
    failed: bool,
    /// A nudge says it changed since the last read began.
    nudged: bool,
}

impl RailPulls {
    /// The pull request at `url` as last read.
    pub(crate) fn get(&self, url: &str) -> Option<&PullRequest> {
        self.read.get(&key(url))?.pr.as_ref()
    }

    /// Whether `url` should be read at `now`.
    fn due(&self, url: &str, now: Instant) -> bool {
        let key = key(url);
        if self.in_flight.contains(&key) || self.in_flight.len() >= MAX_IN_FLIGHT {
            return false;
        }
        self.read.get(&key).is_none_or(|read| {
            let wait = match &read.pr {
                None => RETRY,
                Some(_) if read.nudged && !read.failed => nudge::FLOOR,
                Some(pr) if matches!(pr.state, State::Merged | State::Closed) => SETTLED,
                Some(_) => EVERY,
            };
            now.saturating_duration_since(read.at) >= wait
        })
    }

    fn start(&mut self, url: &str) {
        let key = key(url);
        if let Some(read) = self.read.get_mut(&key) {
            read.nudged = false;
        }
        self.in_flight.insert(key);
    }

    /// Reads the pull request `nudge` is about again soon.
    pub(crate) fn nudge(&mut self, nudge: &Nudge) {
        for (url, read) in &mut self.read {
            let head = read.pr.as_ref().map_or("", |pr| pr.head_ref_oid.as_str());
            read.nudged |= nudge.about_pull(url, head);
        }
    }

    /// Keeps what a read of `url` found. A failed read keeps the pull
    /// request an earlier one found, so it does not blink out.
    pub(crate) fn finish(&mut self, url: &str, found: Option<PullRequest>, now: Instant) {
        let key = key(url);
        self.in_flight.remove(&key);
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
        let read = self.read.entry(key).or_insert(Read {
            pr: None,
            at: now,
            failed: false,
            nudged: false,
        });
        read.at = now;
        read.failed = found.is_none();
        if found.is_some() {
            read.pr = found;
        }
    }
}

/// The address a pull request is kept under.
fn key(url: &str) -> String {
    url.to_ascii_lowercase()
}

/// A pull request as the rail reads it: from a checkout's lookup, or from
/// [`RailPulls`].
pub(crate) enum RailPr<'a> {
    Cached(Ref<'a, PullRequest>),
    Read(&'a PullRequest),
}

impl Deref for RailPr<'_> {
    type Target = PullRequest;

    fn deref(&self) -> &PullRequest {
        match self {
            Self::Cached(pr) => pr,
            Self::Read(pr) => pr,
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

/// Reads the pull request at `url` with `token`. Blocking.
pub(crate) fn read(url: &str, token: &ServerToken) -> crate::Result<Option<PullRequest>> {
    let (owner, repo, number) = parts(url).ok_or(sheprd_github::Error::Status(404))?;
    Ok(sheprd_github::pull_request::by_number(
        &owner,
        &repo,
        number,
        token,
        || false,
        &mut None,
    )?)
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
    /// The pull request at `url` as the rail shows it: a checkout's live
    /// lookup, else the rail's own read, else what the lookups remember of
    /// a dropped one.
    pub(crate) fn rail_pull_request(&self, url: &str) -> Option<RailPr<'_>> {
        let cache = &self.menu.pr_cache;
        if !cache.has_live(url)
            && let Some(pr) = self.rail_pulls.get(url)
        {
            return Some(RailPr::Read(pr));
        }
        cache.by_url(url).map(RailPr::Cached)
    }

    /// The token that reads pull requests of `owner` on GitHub.
    pub(crate) fn rail_token(&self, owner: &str) -> Option<ServerToken> {
        self.pr_tokens()?.for_owner(&Server::GitHub, owner).cloned()
    }

    /// Starts reading the pull requests `pane_id`'s rail shows state for
    /// that no checkout's lookup holds and that are due.
    pub(crate) fn poll_chat_rail_pulls(&mut self, pane_id: &str, cx: &mut Context<Self>) {
        let Some(chat) = self.chats.pane(pane_id).filter(|chat| chat.rail) else {
            return;
        };
        let now = Instant::now();
        for url in chat_urls(chat) {
            if self.menu.pr_cache.has_live(&url) || !self.rail_pulls.due(&url, now) {
                continue;
            }
            let Some(token) = parts(&url).and_then(|(owner, ..)| self.rail_token(&owner)) else {
                continue;
            };
            self.rail_pulls.start(&url);
            cx.spawn(async move |this, cx| {
                let asked = url.clone();
                let result = cx
                    .background_executor()
                    .spawn(async move { read(&asked, &token) })
                    .await;
                let found = result
                    .map_err(|error| tracing::debug!(%error, "Cannot read a rail pull request"))
                    .ok()
                    .flatten();
                let _ = this.update(cx, |this, cx| {
                    this.rail_pulls.finish(&url, found, Instant::now());
                    cx.notify();
                });
            })
            .detach();
        }
    }
}
