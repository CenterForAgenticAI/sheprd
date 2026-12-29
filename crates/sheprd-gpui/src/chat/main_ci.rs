//! CI on the default branch for chats working on it: when a local chat's
//! checkout has the repository's default branch out, its rail shows the
//! checks of that branch's newest commit, running or finished, so a person
//! sees whether `main` is green without opening GitHub. Read in the
//! background, per checkout, more often while checks still run.

use crate::{
    SheprdWindow, i18n::fl, notifications::safe_text, nudges::Pending, shared_reads::Shared,
};
use gpui::Context;
use sheprd_chat_protocol::{
    github_calls::{self, Pace},
    nudge::{self, Kind, Nudge, Target},
};
use sheprd_github::{
    Server, Tokens,
    pull_request::{BranchChecks, Outcome},
};
use sheprd_mods::{ChatMainCi, ChatMainCiCheck};
use std::{
    cell::RefCell,
    collections::{BTreeSet, HashMap},
    rc::Rc,
    time::{Duration, Instant},
};

/// How often a settled run is read again.
const SETTLED: Duration = Duration::from_secs(60);
/// The same while nudges say when the branch or its checks change.
const COVERED_SETTLED: Duration = Duration::from_secs(5 * 60);
/// How often a run with checks still going is read again.
const RUNNING: Duration = Duration::from_secs(15);
/// The same while nudges say when a check ends.
const COVERED_RUNNING: Duration = Duration::from_secs(2 * 60);
/// How long a failed read waits before the next.
const FAILED: Duration = Duration::from_secs(120);
/// Checkouts remembered at once; the least recently read goes first.
const LIMIT: usize = 16;

#[derive(Default)]
struct Entry {
    /// The last answer: `None` when the checkout is on another branch.
    checks: Option<Rc<BranchChecks>>,
    /// When the last read finished, or `None` before the first.
    read: Option<Instant>,
    in_flight: Option<Pending>,
    failed: bool,
    /// A nudge says the branch or its checks changed since the last read
    /// began.
    nudged: bool,
    /// Until when GitHub asked the account to wait, after a rate limit.
    cooldown: Option<Instant>,
}

impl Entry {
    fn due(&self, covered: &BTreeSet<String>, pace: Pace, now: Instant) -> bool {
        if self.in_flight.is_some()
            || pace.refused.is_some()
            || self.cooldown.is_some_and(|until| now < until)
        {
            return false;
        }
        let Some(read) = self.read else {
            return true;
        };
        let running = self.checks.as_ref().is_some_and(|checks| checks.running());
        let covered = self.checks.as_ref().is_some_and(|checks| {
            !checks.awaits_status()
                && covered
                    .iter()
                    .any(|repo| of_repository(&checks.runs_url, repo))
        });
        let wait = if self.failed {
            FAILED
        } else if self.nudged {
            nudge::FLOOR
        } else {
            let wait = match (running, covered) {
                (true, false) => RUNNING,
                (true, true) => COVERED_RUNNING,
                (false, false) => SETTLED,
                (false, true) => COVERED_SETTLED,
            };
            wait.mul_f32(pace.stretch)
        };
        now.duration_since(read) >= wait
    }
}

/// The checkouts read, for every window.
#[derive(Default)]
pub(crate) struct Reads {
    entries: HashMap<String, Entry>,
    /// Repositories nudges report on now.
    covered: BTreeSet<String>,
    /// The last nudge taken, as every window passes on each.
    nudged: u64,
    /// Counts the answers, so each window draws those another one read.
    revision: u64,
}

/// What the window knows of each chat checkout's default-branch CI.
#[derive(Default)]
pub(crate) struct MainCi {
    pub(crate) shared: Shared<Reads>,
    /// The shared reads' revision this window last showed.
    seen: u64,
    /// The focused worktree's folder the Moonframe Details pane last asked
    /// about while drawing, read by the next poll.
    wanted: RefCell<Option<String>>,
}

/// The header's verdict for the run. Counts show only when the listed
/// checks account for it: with more checks than were read, or GitHub's
/// verdict resting on checks not listed, it names the verdict alone.
pub(crate) fn summary(checks: &BranchChecks) -> String {
    let [passed, failed, pending, _] = checks.counts();
    let total = passed + failed + pending;
    let outcome = checks.outcome();
    let counted = !checks.truncated
        && match outcome {
            Some(Outcome::Failed) => failed > 0,
            Some(Outcome::Pending) => pending > 0,
            _ => true,
        };
    let verdict = match outcome {
        Some(Outcome::Failed) => "failed",
        Some(Outcome::Pending) => "running",
        _ => "passed",
    };
    match outcome {
        None => fl!("chat-rail-main-ci-none"),
        _ if !counted => fl!("chat-rail-main-ci-partial", verdict = verdict),
        Some(Outcome::Failed) => fl!("chat-rail-main-ci-failed", count = failed),
        Some(Outcome::Pending) => fl!("chat-rail-main-ci-running", count = pending),
        Some(_) => fl!("chat-rail-main-ci-passed", passed = passed, total = total),
    }
}

/// The theme tone an outcome shows in, as Luau names tones.
fn tone(outcome: Option<Outcome>) -> &'static str {
    match outcome {
        Some(Outcome::Passed) => "success",
        Some(Outcome::Failed) => "danger",
        Some(Outcome::Pending) => "accent",
        Some(Outcome::Skipped) | None => "muted",
    }
}

/// What Luau views get of `checks`: the Luau chat rail and Moonframe's
/// Details pane, with the same words and order as the native rail.
pub(crate) fn mod_view(checks: &BranchChecks) -> ChatMainCi {
    let mut shown: Vec<_> = checks
        .checks()
        .filter(|check| matches!(check.outcome, Outcome::Failed | Outcome::Pending))
        .collect();
    shown.sort_by_key(|check| check.outcome != Outcome::Failed);
    ChatMainCi {
        title: fl!("chat-rail-main-ci", branch = checks.branch.clone()),
        summary: summary(checks),
        tone: tone(checks.outcome()).to_owned(),
        branch: safe_text(&checks.branch, 128),
        headline: safe_text(&checks.headline, 200),
        short_oid: checks.short_oid().to_owned(),
        url: checks.runs_url.clone(),
        checks: shown
            .into_iter()
            .map(|check| ChatMainCiCheck {
                name: safe_text(check.name, 128),
                tone: tone(Some(check.outcome)).to_owned(),
                url: check.url.map(str::to_owned),
            })
            .collect(),
    }
}

/// [`mod_view`] as JSON, for Moonframe's `app.sheprd`.
pub(crate) fn json_view(checks: &BranchChecks) -> serde_json::Value {
    let view = mod_view(checks);
    serde_json::json!({
        "title": view.title,
        "summary": view.summary,
        "tone": view.tone,
        "branch": view.branch,
        "headline": view.headline,
        "short_oid": view.short_oid,
        "url": view.url,
        "checks": view.checks.iter().map(|check| serde_json::json!({
            "name": check.name,
            "tone": check.tone,
            "url": check.url,
        })).collect::<Vec<_>>(),
    })
}

/// How fast the allowance of the account that reads the repository `url` is
/// in lets a timer go.
fn pace(url: &str, tokens: &Tokens) -> Pace {
    let mut parts = url.split('/').skip(2);
    let (host, owner) = (parts.next(), parts.next());
    host.and_then(Server::of_host)
        .zip(owner)
        .and_then(|(server, owner)| tokens.reader(&server, owner))
        .map_or_else(Pace::default, |(_, account)| {
            github_calls::glance(Some(account))
        })
}

/// Whether the GitHub address `url` is in `repo`, as `owner/name`.
fn of_repository(url: &str, repo: &str) -> bool {
    let mut parts = url
        .strip_prefix("https://github.com/")
        .unwrap_or_default()
        .split('/');
    let mut same = |wanted: Option<&str>| match (parts.next(), wanted) {
        (Some(part), Some(wanted)) => part.eq_ignore_ascii_case(wanted),
        _ => false,
    };
    let mut wanted = repo.split('/');
    same(wanted.next()) && same(wanted.next())
}

impl MainCi {
    /// The default branch's checks for the checkout at `cwd`, when it has
    /// that branch out.
    pub(crate) fn get(&self, cwd: &str) -> Option<Rc<BranchChecks>> {
        self.shared.borrow().get(cwd)
    }

    pub(crate) fn new(shared: Shared<Reads>) -> Self {
        Self {
            shared,
            ..Self::default()
        }
    }

    /// Whether some window's read changed what shows since the last look.
    pub(crate) fn changed(&mut self) -> bool {
        let revision = self.shared.borrow().revision;
        std::mem::replace(&mut self.seen, revision) != revision
    }

    /// The checks for the Moonframe Details pane's folder, remembering it
    /// so the next poll reads it; `None` when Details needs none, which
    /// stops those reads.
    pub(crate) fn want(&self, cwd: Option<&str>) -> Option<Rc<BranchChecks>> {
        if self.wanted.borrow().as_deref() != cwd {
            *self.wanted.borrow_mut() = cwd.map(str::to_owned);
        }
        self.get(cwd?)
    }

    /// The link for the Details pane's CI: the runs, or the `check`th
    /// listed check, in [`mod_view`]'s order.
    pub(crate) fn wanted_url(&self, check: Option<usize>) -> Option<String> {
        let wanted = self.wanted.borrow();
        let view = mod_view(&*self.get(wanted.as_deref()?)?);
        match check {
            None => Some(view.url),
            Some(index) => view.checks.into_iter().nth(index)?.url,
        }
    }

    /// Keeps `checks` for `cwd` as a fresh read, for previews.
    #[cfg(any(test, feature = "mockup"))]
    pub(crate) fn seed(&mut self, cwd: &str, checks: BranchChecks) {
        let mut shared = self.shared.borrow_mut();
        let entry = shared.entries.entry(cwd.to_owned()).or_default();
        entry.checks = Some(Rc::new(checks));
        entry.read = Some(Instant::now());
    }
}

impl Reads {
    fn get(&self, cwd: &str) -> Option<Rc<BranchChecks>> {
        self.entries.get(cwd)?.checks.clone()
    }

    /// Sets the repositories (`owner/name`, lowercase) nudges report on now.
    pub(crate) fn cover(&mut self, repos: &BTreeSet<String>) {
        if self.covered != *repos {
            self.covered.clone_from(repos);
        }
    }

    /// Whether `cwd` is due a read.
    fn due(&self, cwd: &str, now: Instant) -> bool {
        self.due_at(cwd, Pace::default(), now)
    }

    /// [`Self::due`] at the pace the allowance of the account that reads
    /// `cwd`'s repository lets its timer go.
    fn due_at(&self, cwd: &str, pace: Pace, now: Instant) -> bool {
        self.entries
            .get(cwd)
            .map_or(pace.refused.is_none(), |entry| {
                entry.due(&self.covered, pace, now)
            })
    }

    /// Marks `cwd` as being read when it is due; whether it was.
    fn start(&mut self, cwd: &str, pace: Pace, now: Instant) -> bool {
        if !self.due_at(cwd, pace, now) {
            return false;
        }
        if !self.entries.contains_key(cwd) && self.entries.len() >= LIMIT {
            let oldest = self
                .entries
                .iter()
                .filter(|(_, entry)| entry.in_flight.is_none())
                .min_by_key(|(_, entry)| entry.read)
                .map(|(key, _)| key.clone());
            match oldest {
                Some(key) => {
                    self.entries.remove(&key);
                }
                None => return false,
            }
        }
        let entry = self.entries.entry(cwd.to_owned()).or_default();
        entry.in_flight = Some(Pending::default());
        entry.nudged = false;
        true
    }

    /// Reads soon again the checkouts whose default branch nudge number
    /// `seq` is about: a push to it, or a check on its newest commit.
    pub(crate) fn nudge(&mut self, seq: u64, nudge: &Nudge) {
        if seq <= self.nudged {
            return;
        }
        self.nudged = seq;
        if matches!(nudge.target(), Target::Pull(_)) {
            return;
        }
        for entry in self.entries.values_mut() {
            entry.nudged |= entry
                .checks
                .as_ref()
                .is_some_and(|checks| concerns(checks, nudge));
            if let Some(pending) = &mut entry.in_flight {
                pending.remember(nudge);
            }
        }
    }

    /// Keeps a read's answer; whether what shows changed.
    fn finish(
        &mut self,
        cwd: &str,
        result: sheprd_github::Result<Option<BranchChecks>>,
        cooldown: Option<Duration>,
        now: Instant,
    ) -> bool {
        let entry = self.entries.entry(cwd.to_owned()).or_default();
        let pending = entry.in_flight.take();
        entry.read = Some(now);
        entry.cooldown = cooldown.and_then(|wait| now.checked_add(wait));
        match result {
            Ok(checks) => {
                entry.failed = false;
                if let (Some(pending), Some(checks)) = (pending, &checks) {
                    entry.nudged |= pending.any(|event| concerns(checks, event));
                }
                entry.checks = checks.map(Rc::new);
                self.revision = self.revision.wrapping_add(1);
            }
            Err(error) => {
                // What showed stays until a read succeeds again.
                tracing::debug!(category = "main_ci", %error, "Default branch CI read failed");
                entry.failed = true;
                return false;
            }
        }
        true
    }
}

fn concerns(checks: &BranchChecks, nudge: &Nudge) -> bool {
    of_repository(&checks.runs_url, nudge.repo())
        && match nudge.target() {
            Target::Branch(branch) => nudge.kind() == Kind::Base && *branch == checks.branch,
            Target::Head(head) => head.eq_ignore_ascii_case(&checks.oid),
            Target::Pull(_) => false,
        }
}

impl SheprdWindow {
    /// The default branch's CI for `chat`, when it runs locally in a
    /// checkout that has that branch out.
    pub(crate) fn chat_main_ci(&self, chat: &super::chats::ChatPane) -> Option<Rc<BranchChecks>> {
        if !chat.target.is_local() {
            return None;
        }
        self.main_ci.get(super::view::chat_cwd(chat)?)
    }

    /// Reads the default branch's CI for the local chat at `pane_id` when due.
    pub(crate) fn poll_chat_main_ci(&mut self, pane_id: &str, cx: &mut Context<Self>) {
        let Some(chat) = self.chats.pane(pane_id) else {
            return;
        };
        if !chat.target.is_local() {
            return;
        }
        let Some(cwd) = super::view::chat_cwd(chat) else {
            return;
        };
        if self.main_ci.shared.borrow().due(cwd, Instant::now()) {
            let cwd = cwd.to_owned();
            self.poll_main_ci_at(cwd, cx);
        }
    }

    /// Reads the default branch's CI for the folder Moonframe's Details pane
    /// last showed, when due.
    pub(crate) fn poll_wanted_main_ci(&mut self, cx: &mut Context<Self>) {
        // Details may have closed since it last drew.
        if !self.hosted || !self.config.features.moonframe_tools || !self.details_position.visible()
        {
            self.main_ci.want(None);
            return;
        }
        let wanted = self
            .main_ci
            .wanted
            .borrow()
            .as_deref()
            .filter(|cwd| self.main_ci.shared.borrow().due(cwd, Instant::now()))
            .map(str::to_owned);
        if let Some(cwd) = wanted {
            self.poll_main_ci_at(cwd, cx);
        }
    }

    /// Reads the default branch's CI for the local checkout at `cwd`, due
    /// as the callers checked; account tokens are built only then.
    fn poll_main_ci_at(&mut self, cwd: String, cx: &mut Context<Self>) {
        if !self.main_signed_in() {
            return;
        }
        let Some(tokens) = self.main_tokens() else {
            return;
        };
        let reads = self.main_ci.shared.clone();
        // Before the first read, which looks itself, its account is unknown.
        let pace = reads
            .borrow()
            .get(&cwd)
            .map_or_else(Pace::default, |checks| pace(&checks.runs_url, &tokens));
        let now = Instant::now();
        if !reads.borrow_mut().start(&cwd, pace, now) {
            return;
        }
        cx.spawn(async move |this, cx| {
            let key = cwd.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    let mut cooldown = None;
                    let result = sheprd_github::pull_request::default_branch_checks(
                        &cwd,
                        &tokens,
                        || false,
                        &mut cooldown,
                    );
                    (result, cooldown)
                })
                .await;
            let (result, cooldown) = result;
            // Also when its window closed: the others wait for it.
            let changed = reads
                .borrow_mut()
                .finish(&key, result, cooldown, Instant::now());
            if changed {
                let _ = this.update(cx, |_, cx| cx.notify());
            }
        })
        .detach();
    }
}

#[cfg(test)]
mod tests;
