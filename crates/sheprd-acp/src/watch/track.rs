//! What changed on a watched pull request between two looks at it: a pure
//! diff of [`Snapshot`]s into [`Event`]s, so the rules are tested without
//! GitHub.
//!
//! Only people the project let in and known review bots make an event
//! ([`PullAuthor`]); what anyone else writes is counted for the person alone.
//! Nothing GitHub's users wrote reaches an event: check names, logins, and
//! states are read into fixed words (`&'static str`) and counts, and the
//! only links kept are the watched repository's own, made of numbers
//! ([`super::inert`]). Whoever writes a workflow or comments on a pull
//! request cannot word the agent's prompt.

use std::{collections::BTreeMap, fmt};

use sheprd_chat_protocol::{PullAuthor, RailTone};

/// Where a pull request stood when GitHub was last asked.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct Snapshot {
    pub state: State,
    /// The commit its branch points at.
    pub head: String,
    /// GitHub says the branch conflicts with its base.
    pub conflicting: bool,
    /// `APPROVED`, `CHANGES_REQUESTED`, or `REVIEW_REQUIRED`.
    pub decision: Option<String>,
    pub reviews: Counted,
    pub comments: Counted,
    /// Greptile's comments, which it edits when it reviews again.
    pub summaries: Vec<Summary>,
    /// The latest review threads, for replies on code lines.
    pub threads: Vec<Thread>,
    /// Resolution by id for conversations opened by trusted reviewers and bots.
    pub trusted_resolved: BTreeMap<String, bool>,
    /// Other open conversations count in the rail but cannot wake the agent.
    pub other_open: usize,
    /// A reviewer's latest opinion asks for changes, which `decision` leaves
    /// out where reviews are optional.
    pub changes_requested: bool,
    /// The checks of the head commit.
    pub checks: Vec<Check>,
    /// Whether `checks` holds every one: false when there were more pages
    /// than a look reads, so the checks are never taken as done.
    pub complete: bool,
}

impl Snapshot {
    pub(super) fn unresolved(&self) -> usize {
        self.other_open
            + self
                .trusted_resolved
                .values()
                .filter(|&&resolved| !resolved)
                .count()
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum State {
    #[default]
    Open,
    Closed,
    Merged,
}

/// How many reviews or comments there are, with the latest described,
/// oldest first.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct Counted {
    pub total: u64,
    /// The latest few.
    pub latest: Vec<Note>,
}

/// One comment or review: whose, and what a review decided.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Note {
    pub by: PullAuthor,
    pub verdict: Option<&'static str>,
}

/// A trusted author's [`Note`], such as `a collaborator (approved)`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Voice {
    pub who: &'static str,
    pub verdict: Option<&'static str>,
}

impl fmt::Display for Voice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.who)?;
        match self.verdict {
            Some(verdict) => write!(f, " ({verdict})"),
            None => Ok(()),
        }
    }
}

/// A comment of Greptile's on the pull request.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct Summary {
    /// GitHub's id for it.
    pub id: String,
    /// When it was written, as GitHub writes it, only ever compared.
    pub created: Option<String>,
    /// When it was last edited, as GitHub writes it, only ever compared.
    pub edited: Option<String>,
    /// The confidence it gives, out of 5.
    pub score: Option<u8>,
}

/// A review thread on code lines.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct Thread {
    /// GitHub's id for it.
    pub id: String,
    pub comments: Counted,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Check {
    /// GitHub's id for this run of it, or a status's context.
    pub id: String,
    pub outcome: Outcome,
    /// Its log, when it is one of the watched repository's runs.
    pub url: Option<String>,
}

impl Check {
    /// Whether it is a commit status still to come, whose end webhooks made
    /// before `status` was among their events do not report.
    pub(crate) fn awaits_status(&self) -> bool {
        self.outcome == Outcome::Pending && self.id.starts_with("status:")
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Outcome {
    Pending,
    /// Passed, or neutral or skipped, which block nothing.
    Passed,
    /// How it failed: `failed`, `timed out`, and the like.
    Failed(&'static str),
}

/// One thing worth telling the agent.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Event {
    CheckFailed {
        how: &'static str,
        url: Option<String>,
    },
    CheckPassed {
        url: Option<String>,
    },
    /// Every check of `head` has ended.
    ChecksDone {
        head: String,
        total: usize,
        failed: usize,
    },
    Decision(&'static str),
    /// New reviews, each described.
    Reviews(Vec<Voice>),
    /// New comments, each by whom.
    Comments(Vec<Voice>),
    /// Greptile edited a comment it had already posted, with the
    /// confidence it now gives.
    SummaryEdited(Option<u8>),
    /// The confidence a new comment of Greptile's gives, out of 5.
    Scored(u8),
    /// New comments on code lines by trusted others.
    Replies(u64),
    ConversationsResolved,
    Conflicts,
    Merged,
    Closed,
}

impl Event {
    /// Whether it is one check's news, which an update may sum up.
    pub(crate) fn of_a_check(&self) -> bool {
        matches!(self, Self::CheckFailed { .. } | Self::CheckPassed { .. })
    }

    /// Whether it wakes the agent by itself; a passing check only counts
    /// toward the summary unless the watch asked for each.
    pub(crate) fn wakes(&self, each: bool) -> bool {
        each || !matches!(self, Self::CheckPassed { .. })
    }

    /// Whether it is sent at once with whatever else waits, rather than
    /// after a moment that gathers others that come with it.
    pub(crate) fn urgent(&self) -> bool {
        matches!(self, Self::ChecksDone { .. } | Self::Merged | Self::Closed)
    }

    /// The line the agent reads for it.
    pub(crate) fn line(&self) -> String {
        let link = |url: &Option<String>| {
            url.as_deref()
                .map(|url| format!(" Log: {url}"))
                .unwrap_or_default()
        };
        match self {
            Self::CheckFailed { how, url } => format!("A check {how}.{}", link(url)),
            Self::CheckPassed { url } => format!("A check passed.{}", link(url)),
            Self::ChecksDone {
                head,
                total,
                failed,
            } => {
                let short: String = head.chars().take(7).collect();
                if *failed == 0 {
                    format!("All {total} checks on {short} passed.")
                } else {
                    format!("All {total} checks on {short} finished: {failed} failed.")
                }
            }
            Self::Decision(decision) => format!("Review decision is now {decision}."),
            Self::Reviews(by) => format!("New review from {}.", people(by)),
            Self::Comments(by) => format!("New comment from {}.", people(by)),
            Self::SummaryEdited(None) => "A review bot updated its comment.".to_owned(),
            Self::SummaryEdited(Some(score)) => {
                format!("A review bot updated its comment: confidence {score}/5.")
            }
            Self::Scored(score) => format!("A review bot gave confidence {score}/5."),
            Self::Replies(1) => "A new comment on its code lines.".to_owned(),
            Self::Replies(count) => format!("{count} new comments on its code lines."),
            Self::ConversationsResolved => {
                "The last open review conversation was resolved.".to_owned()
            }
            Self::Conflicts => "It now conflicts with its base branch.".to_owned(),
            Self::Merged => "It was merged; Sheprd stopped watching it.".to_owned(),
            Self::Closed => "It was closed; Sheprd stopped watching it.".to_owned(),
        }
    }
}

fn people(by: &[Voice]) -> String {
    let mut names: Vec<String> = by.iter().take(5).map(ToString::to_string).collect();
    if by.len() > names.len() {
        names.push(format!("{} more", by.len() - names.len()));
    }
    names.join(", ")
}

/// What one watch knows of its pull request.
#[derive(Debug, Default)]
pub(crate) struct Tracker {
    last: Option<Snapshot>,
    /// The head whose checks were summed up, so it is summed up once.
    summarized: Option<String>,
    /// The head seen with every check ended once; summed up when the next
    /// look agrees, as a workflow may start only after another ends.
    settling: Option<String>,
    /// Comments and reviews from outside the project since the first look.
    outside: u64,
}

impl Tracker {
    /// The last snapshot, if GitHub answered once.
    pub(crate) fn last(&self) -> Option<&Snapshot> {
        self.last.as_ref()
    }

    /// How many comments and reviews from outside the project came since the
    /// first look, none of which made an event.
    pub(crate) fn outside(&self) -> u64 {
        self.outside
    }

    /// Whether its checks just ended and the next look sums them up.
    pub(crate) fn settling(&self) -> bool {
        self.settling.is_some()
    }

    /// What changed since the last look. The first look only learns where
    /// the pull request stands.
    pub(crate) fn observe(&mut self, new: Snapshot) -> Vec<Event> {
        let done = done(&new);
        let Some(old) = self.last.take() else {
            if done {
                self.summarized = Some(new.head.clone());
            }
            self.last = Some(new);
            return Vec::new();
        };
        let mut events = Vec::new();
        // A status keeps its context's id on every commit: a new head's
        // checks are all news.
        let same_head = old.head == new.head;
        for check in &new.checks {
            let before = old
                .checks
                .iter()
                .filter(|_| same_head)
                .find(|known| known.id == check.id)
                .map(|known| &known.outcome);
            match &check.outcome {
                Outcome::Failed(how) if !matches!(before, Some(Outcome::Failed(_))) => {
                    events.push(Event::CheckFailed {
                        how,
                        url: check.url.clone(),
                    });
                }
                Outcome::Passed if before != Some(&Outcome::Passed) => {
                    events.push(Event::CheckPassed {
                        url: check.url.clone(),
                    });
                }
                _ => {}
            }
        }
        self.sum_up(&new, done, &mut events);
        if new.decision != old.decision {
            match new.decision.as_deref() {
                Some("APPROVED") => events.push(Event::Decision("approved")),
                Some("CHANGES_REQUESTED") => events.push(Event::Decision("changes requested")),
                _ => {}
            }
        }
        let (reviews, outside) = fresh(&old.reviews, &new.reviews);
        self.outside += outside;
        if !reviews.is_empty() {
            events.push(Event::Reviews(reviews));
        }
        let (comments, outside) = fresh(&old.comments, &new.comments);
        self.outside += outside;
        if !comments.is_empty() {
            events.push(Event::Comments(comments));
        }
        events.extend(summaries(&old.summaries, &new.summaries));
        let (replies, outside) = replies(&old.threads, &new.threads);
        self.outside += outside;
        if replies > 0 {
            events.push(Event::Replies(replies));
        }
        // A resolution need not come with a reply. A conversation that was
        // deleted or fell out of the query window did not get resolved.
        if new.state == State::Open
            && new.unresolved() == 0
            && old
                .trusted_resolved
                .iter()
                .any(|(id, resolved)| !resolved && new.trusted_resolved.get(id) == Some(&true))
        {
            events.push(Event::ConversationsResolved);
        }
        if new.conflicting && !old.conflicting {
            events.push(Event::Conflicts);
        }
        match (old.state, new.state) {
            (State::Merged, _) | (_, State::Open) => {}
            (_, State::Merged) => events.push(Event::Merged),
            (State::Open, State::Closed) => events.push(Event::Closed),
            (State::Closed, State::Closed) => {}
        }
        self.last = Some(new);
        events
    }

    /// Sums up the checks of `new`'s head once they ended on two looks.
    fn sum_up(&mut self, new: &Snapshot, done: bool, events: &mut Vec<Event>) {
        if !done {
            // A rerun is summed up again once it ends.
            if self.summarized.as_deref() == Some(new.head.as_str()) {
                self.summarized = None;
            }
            self.settling = None;
        } else if self.summarized.as_deref() != Some(new.head.as_str()) {
            if self.settling.as_deref() == Some(new.head.as_str()) {
                self.summarized = Some(new.head.clone());
                self.settling = None;
                events.push(Event::ChecksDone {
                    head: new.head.clone(),
                    total: new.checks.len(),
                    failed: new
                        .checks
                        .iter()
                        .filter(|check| matches!(check.outcome, Outcome::Failed(_)))
                        .count(),
                });
            } else {
                self.settling = Some(new.head.clone());
            }
        }
    }
}

/// Whether there are checks, all of them read, and none still runs.
fn done(snapshot: &Snapshot) -> bool {
    snapshot.complete
        && !snapshot.checks.is_empty()
        && snapshot
            .checks
            .iter()
            .all(|check| check.outcome != Outcome::Pending)
}

/// What `new` counts beyond `old`, other than the watcher's own: the trusted
/// ones, and how many came from outside. One a look did not read, as more
/// came than it asks for, counts as outside, so a flood hides nothing.
fn fresh(old: &Counted, new: &Counted) -> (Vec<Voice>, u64) {
    let added = new.total.saturating_sub(old.total);
    let read = usize::try_from(added)
        .unwrap_or(usize::MAX)
        .min(new.latest.len());
    let mut voices = Vec::new();
    let mut outside = added.saturating_sub(read as u64);
    for note in &new.latest[new.latest.len() - read..] {
        match note.by {
            PullAuthor::Own => {}
            PullAuthor::Trusted(who) | PullAuthor::Bot(who) => voices.push(Voice {
                who,
                verdict: note.verdict,
            }),
            PullAuthor::Outside => outside += 1,
        }
    }
    (voices, outside)
}

/// What Greptile's comments say anew: one line for all it edited since
/// `old`, and the confidence of one `old` did not know, whose posting is
/// told as any comment's.
fn summaries(old: &[Summary], new: &[Summary]) -> Vec<Event> {
    let mut edited = false;
    let (mut now, mut first) = (None, None);
    for summary in new {
        match old.iter().find(|known| known.id == summary.id) {
            Some(known) if summary.edited.is_some() && known.edited != summary.edited => {
                edited = true;
                now = now.or(summary.score);
            }
            Some(_) => {}
            None => first = first.or(summary.score),
        }
    }
    let edited = edited.then_some(Event::SummaryEdited(now));
    edited.into_iter().chain(first.map(Event::Scored)).collect()
}

/// Comments on code lines added since `old`, by trusted others and from
/// outside. All of a thread `old` did not know are new.
fn replies(old: &[Thread], new: &[Thread]) -> (u64, u64) {
    let none = Counted::default();
    new.iter().fold((0, 0), |(trusted, outside), thread| {
        let before = old
            .iter()
            .find(|known| known.id == thread.id)
            .map_or(&none, |known| &known.comments);
        let (voices, others) = fresh(before, &thread.comments);
        (trusted + voices.len() as u64, outside + others)
    })
}

/// How the rail sums up `snapshot`, and its tone.
pub(crate) fn status(snapshot: &Snapshot) -> (String, RailTone) {
    match snapshot.state {
        State::Merged => return ("merged".to_owned(), RailTone::Success),
        State::Closed => return ("closed".to_owned(), RailTone::Muted),
        State::Open => {}
    }
    let total = snapshot.checks.len();
    let failed = snapshot
        .checks
        .iter()
        .filter(|check| matches!(check.outcome, Outcome::Failed(_)))
        .count();
    let pending = snapshot
        .checks
        .iter()
        .filter(|check| check.outcome == Outcome::Pending)
        .count();
    let tone = if failed > 0 || snapshot.conflicting {
        RailTone::Danger
    } else if done(snapshot) {
        RailTone::Success
    } else {
        RailTone::Accent
    };
    let more = if snapshot.complete { "" } else { "+" };
    let mut text = if total == 0 {
        "waiting for checks".to_owned()
    } else if pending > 0 {
        format!("{pending} of {total}{more} checks running")
    } else if failed > 0 {
        format!("{failed} of {total}{more} checks failed")
    } else {
        format!("{total}{more} checks passed")
    };
    if failed > 0 && pending > 0 {
        text.push_str(&format!(", {failed} failed"));
    }
    if snapshot.conflicting {
        text.push_str(", conflicts");
    }
    (text, tone)
}
