//! Who reviews the pull request a chat rail leads with, its branch's own,
//! and asking one of them for another review. Read in the background from a
//! window tick, for on-screen chats only: each pull request at most every
//! [`EVERY`], [`MAX_IN_FLIGHT`] at once, and [`MAX_KEPT`] kept. A read that
//! fails leaves the rail with GitHub's overall decision alone.

use crate::{
    SheprdWindow,
    avatars::ProfileAvatars,
    chat::rail_pulls::Key,
    github::{Server, ServerToken},
    i18n::{Localize, fl},
    pr_actions::{
        self, Action, Target,
        reviewers::{self, Reviewer, Verdict},
    },
    shared_reads::Shared,
    window::Flash,
};
use gpui::{Context, Image};
use sheprd_chat_protocol::{
    github_calls::{self, Pace},
    nudge::{self, Nudge},
};
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;

/// How often a shown pull request's reviewers are read again.
const EVERY: Duration = Duration::from_secs(60);
/// The same while nudges say when it was reviewed.
const COVERED: Duration = Duration::from_secs(5 * 60);
/// How long one that could not be read waits before it is tried again.
const RETRY: Duration = Duration::from_secs(300);
/// Reads at once, across every chat and window.
const MAX_IN_FLIGHT: usize = 2;
/// Pull requests kept; the oldest read goes first.
const MAX_KEPT: usize = 16;

/// One window's reviewers: the reads every window shares, and what it is
/// asking for itself.
#[derive(Default)]
pub(crate) struct RailReviewers {
    pub(crate) shared: Shared<Reads>,
    /// The shared reads' revision this window last showed.
    seen: u64,
    avatars: ProfileAvatars,
    actions: pr_actions::Actions,
    /// The pull request and login a request for review is running for.
    asking: Option<(Key, String)>,
}

/// The reviewers read, for every window.
#[derive(Default)]
pub(crate) struct Reads {
    read: HashMap<Key, Read>,
    /// Whether a review changed while this account was reading it.
    in_flight: HashMap<Key, bool>,
    /// Repositories nudges report on now.
    covered: BTreeSet<String>,
    /// Reads that began before GitHub accepted a request for review, whose
    /// answers may still say the reviewer was not asked.
    outdated: HashSet<Key>,
    /// The last nudge taken, as every window passes on each.
    nudged: u64,
    /// Counts the answers, so each window draws those another one read.
    revision: u64,
}

struct Read {
    reviewers: Rc<[Reviewer]>,
    failed: bool,
    at: Instant,
    /// A nudge says it changed since the last read began.
    nudged: bool,
}

impl RailReviewers {
    pub(crate) fn new(shared: Shared<Reads>) -> Self {
        Self {
            shared,
            ..Self::default()
        }
    }

    /// Whether some window's read changed what shows since the last look.
    fn changed(&mut self) -> bool {
        let revision = self.shared.borrow().revision;
        std::mem::replace(&mut self.seen, revision) != revision
    }

    pub(crate) fn avatar(&self, reviewer: &Reviewer) -> Option<Arc<Image>> {
        self.avatars.get(reviewer.avatar.as_deref()?)
    }

    /// Whether `login` is being asked to review `url` now.
    pub(crate) fn asking(&self, url: &str, login: &str) -> bool {
        self.asking
            .as_ref()
            .is_some_and(|(asked, who)| asked.url.eq_ignore_ascii_case(url) && who == login)
    }

    fn poll_avatars(&mut self) -> bool {
        let shared = self.shared.borrow();
        let urls = shared
            .read
            .values()
            .flat_map(|read| read.reviewers.iter())
            .filter_map(|reviewer| reviewer.avatar.as_deref());
        self.avatars.poll(urls)
    }

    fn ask(
        &mut self,
        target: Target,
        key: Key,
        login: &str,
        token: ServerToken,
    ) -> sheprd_github::Result<()> {
        if self.actions.running().is_some() {
            return Err(pr_actions::Error::Busy.into());
        }
        let id = self
            .shared
            .borrow()
            .get(&key)
            .iter()
            .find(|reviewer| reviewer.login == login)
            .and_then(|reviewer| reviewer.id.clone())
            .ok_or(pr_actions::Error::Target)?;
        let action = Action::RequestReview(id);
        self.actions.track(Some(target));
        crate::day_journal::start_pull_action(
            &mut self.actions,
            action,
            &[],
            token,
            &mut pr_actions::Writes::default(),
        )?;
        self.asking = Some((key, login.to_owned()));
        Ok(())
    }

    /// Takes the finished request. Once GitHub accepted it, the reviewer
    /// waits at once, before the next read says so.
    fn settle(&mut self) -> Option<Result<String, String>> {
        self.actions.poll();
        if !self.actions.take_settled() {
            return None;
        }
        let (key, login) = self.asking.take()?;
        if let Some(error) = self.actions.error() {
            return Some(Err(error.localize()));
        }
        Some(Ok(self.shared.borrow_mut().asked(&key, login)))
    }
}

impl Reads {
    fn get(&self, key: &Key) -> Rc<[Reviewer]> {
        self.read
            .get(key)
            .map_or_else(|| Rc::from([]), |read| read.reviewers.clone())
    }

    /// Sets the repositories (`owner/name`, lowercase) nudges report on now.
    pub(crate) fn cover(&mut self, repos: &BTreeSet<String>) {
        if self.covered != *repos {
            self.covered.clone_from(repos);
        }
    }

    /// Reads the pull request nudge number `seq` is about again soon.
    pub(crate) fn nudge(&mut self, seq: u64, nudge: &Nudge) {
        if seq <= self.nudged {
            return;
        }
        self.nudged = seq;
        // Checks change no review, and are known by a commit alone.
        for (key, read) in &mut self.read {
            read.nudged |= nudge.about_pull(&key.url, "");
        }
        for (key, changed) in &mut self.in_flight {
            *changed |= nudge.about_pull(&key.url, "");
        }
    }

    fn due(&self, key: &Key, pace: Pace, now: Instant) -> bool {
        if self.in_flight.contains_key(key)
            || self.in_flight.len() >= MAX_IN_FLIGHT
            || pace.refused.is_some()
        {
            return false;
        }
        self.read.get(key).is_none_or(|read| {
            let wait = if read.failed {
                RETRY
            } else if read.nudged {
                nudge::FLOOR
            } else if nudge::covers_pull(&self.covered, &key.url) {
                COVERED.mul_f32(pace.stretch)
            } else {
                EVERY.mul_f32(pace.stretch)
            };
            now.saturating_duration_since(read.at) >= wait
        })
    }

    fn start(&mut self, key: &Key) {
        if let Some(read) = self.read.get_mut(key) {
            read.nudged = false;
        }
        self.in_flight.insert(key.clone(), false);
    }

    /// Keeps what a read of `url` found; a failed one keeps what an earlier
    /// read found, so names do not blink out.
    fn finish(&mut self, key: Key, found: Option<Vec<Reviewer>>, now: Instant) {
        let nudged = self.in_flight.remove(&key).unwrap_or_default();
        if self.outdated.remove(&key) {
            return;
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
        let read = self.read.entry(key).or_insert(Read {
            reviewers: Rc::from([]),
            failed: false,
            at: now,
            nudged: false,
        });
        read.nudged |= nudged;
        read.at = now;
        read.failed = found.is_none();
        if let Some(found) = found {
            read.reviewers = found.into();
        }
        self.revision = self.revision.wrapping_add(1);
    }

    /// Notes that GitHub asked `login` to review `url`; the name to say it by.
    fn asked(&mut self, key: &Key, login: String) -> String {
        if self.in_flight.contains_key(key) {
            self.outdated.insert(key.clone());
        }
        let Some(read) = self.read.get_mut(key) else {
            return login;
        };
        let mut reviewers = read.reviewers.to_vec();
        let Some(reviewer) = reviewers
            .iter_mut()
            .find(|reviewer| reviewer.login == login)
        else {
            return login;
        };
        reviewer.verdict = Verdict::Waiting;
        let name = reviewer.name.clone();
        read.reviewers = reviewers.into();
        self.revision = self.revision.wrapping_add(1);
        name
    }
}

impl SheprdWindow {
    /// A person who asked for changes, an app that commented, one who
    /// approved, and one still asked.
    #[cfg(any(test, all(feature = "mockup", feature = "integration-test")))]
    pub(crate) fn seed_rail_reviewers(&self, url: &str) {
        let reviewer = |name: &str, bot: bool, verdict, unresolved| Reviewer {
            id: (!bot).then(|| "U_fixture".to_owned()),
            login: name.to_lowercase().replace(' ', "-"),
            name: name.to_owned(),
            avatar: None,
            bot,
            unresolved,
            verdict,
        };
        let found = vec![
            reviewer("Jonas Weber", false, Verdict::Waiting, 0), // i18n: data
            reviewer("Maya Chen", false, Verdict::ChangesRequested, 0), // i18n: data
            reviewer("greptile-apps", true, Verdict::Commented, 2), // i18n: data
            reviewer("Ines Novak", false, Verdict::Approved, 0), // i18n: data
        ];
        self.rail_reviewers.shared.borrow_mut().finish(
            self.reviewer_key(url),
            Some(found),
            Instant::now(),
        );
    }

    fn reviewer_key(&self, url: &str) -> Key {
        let tokens = self.pr_tokens();
        let account = crate::chat::rail_pulls::parts(url)
            .and_then(|(owner, ..)| tokens.as_ref()?.reader(&Server::GitHub, &owner))
            .map_or("", |(_, account)| account);
        Key::new(url, account)
    }

    /// Read the same account's answer that polling and review requests use.
    pub(crate) fn reviewers_for(&self, url: &str) -> Rc<[Reviewer]> {
        self.rail_reviewers
            .shared
            .borrow()
            .get(&self.reviewer_key(url))
    }

    /// Starts reading who reviews `pane_id`'s own pull request, when due.
    pub(crate) fn poll_chat_reviewers(&mut self, pane_id: &str, cx: &mut Context<Self>) {
        let Some(url) = self
            .chats
            .pane(pane_id)
            .filter(|chat| chat.rail)
            .and_then(|chat| self.chat_own_pull_request(chat))
            .map(|pull| pull.url)
        else {
            return;
        };
        // Only an open one still waits for anyone.
        let Some(target) = self
            .rail_pull_request(&url)
            .and_then(|pr| Target::try_from(&*pr).ok())
        else {
            return;
        };
        let Some(tokens) = self.pr_tokens() else {
            return;
        };
        let Some((token, account)) = tokens.reader(&Server::GitHub, &target.owner) else {
            return;
        };
        let pace = github_calls::glance(Some(account));
        let reads = self.rail_reviewers.shared.clone();
        let key = Key::new(&url, account);
        if !reads.borrow().due(&key, pace, Instant::now()) {
            return;
        }
        let token = token.clone();
        reads.borrow_mut().start(&key);
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_executor()
                .spawn(async move { reviewers::read(&target, &token) })
                .await
                .map_err(|error| tracing::debug!(%error, "Cannot read a pull request's reviewers"))
                .ok();
            // Also when its window closed: the others wait for it.
            reads.borrow_mut().finish(key, found, Instant::now());
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
    }

    /// Asks `login` for another review of the pull request at `url`.
    pub(crate) fn ask_rail_review(&mut self, url: &str, login: &str, cx: &mut Context<Self>) {
        let target = self
            .rail_pull_request(url)
            .ok_or(pr_actions::Error::Target.into())
            .and_then(|pr| Target::try_from(&*pr));
        let result = target.and_then(|target| {
            let tokens = self
                .pr_tokens()
                .ok_or(sheprd_github::Error::Authentication)?;
            let (token, account) = tokens
                .reader(&Server::GitHub, &target.owner)
                .ok_or(sheprd_github::Error::Authentication)?;
            self.rail_reviewers
                .ask(target, Key::new(url, account), login, token.clone())
        });
        if let Err(error) = result {
            self.show_flash(
                Flash::warning(fl!("chat-rail-review-ask-failed", error = error.localize())),
                cx,
            );
        }
        cx.notify();
    }

    /// Takes loaded pictures, the finished request for review, and what any
    /// window read of reviewers and the default branch. Called
    /// from the window's poll task; returns whether anything changed.
    pub(crate) fn update_rail_reviewers(&mut self, cx: &mut Context<Self>) -> bool {
        let changed = self.rail_reviewers.poll_avatars()
            | self.rail_reviewers.changed()
            | self.main_ci.changed();
        let flash = match self.rail_reviewers.settle() {
            None => return changed,
            Some(Ok(name)) => Flash::success(fl!("chat-rail-review-asked", name = name)),
            Some(Err(error)) => Flash::warning(fl!("chat-rail-review-ask-failed", error = error)),
        };
        self.show_flash(flash, cx);
        true
    }
}
