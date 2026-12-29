//! Where the watched pull requests stand, in the few facts the Get PRs
//! ready panel shows ([`crate::session`]'s `prs_ready`).

use serde::Serialize;

use super::{Outcome, Snapshot, State, Watch};

/// One pull request; `prs_ready.luau` in `sheprd-automation` reads these.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub(crate) struct Standing {
    pub url: String,
    /// `OWNER/REPO#N`.
    pub name: String,
    pub number: u64,
    pub state: &'static str,
    /// Why GitHub could not be asked last.
    pub error: Option<String>,
    /// `None` until GitHub answered once.
    pub checks: Option<Checks>,
    pub conflicting: bool,
    pub decision: Option<String>,
    /// Whether GitHub's decision or any one reviewer asks for changes.
    pub changes_requested: bool,
    /// Review conversations nobody resolved.
    pub unresolved: usize,
    /// The confidence a review bot last gave, of 5.
    pub score: Option<u8>,
}

/// One that was merged or closed, which ends its watch.
#[derive(Clone, Debug)]
pub(crate) struct Ended {
    pub standing: Standing,
    /// Whether a look found it open before.
    pub seen: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub(crate) struct Checks {
    pub total: usize,
    pub failed: usize,
    pub pending: usize,
    /// Whether every check was read.
    pub complete: bool,
}

impl Standing {
    pub(super) fn of(watch: &Watch) -> Self {
        let last = watch.tracker.last();
        Self {
            url: watch.pull.url.clone(),
            name: format!("{}#{}", watch.pull.repo, watch.pull.number),
            number: watch.pull.number,
            state: match last.map(|last| last.state) {
                None | Some(State::Open) => "open",
                Some(State::Merged) => "merged",
                Some(State::Closed) => "closed",
            },
            error: watch
                .error
                .as_deref()
                .map(|error| sheprd_chat_protocol::excerpt::one_line(error, 120)),
            checks: last.map(checks),
            conflicting: last.is_some_and(|last| last.conflicting),
            decision: last.and_then(|last| last.decision.clone()),
            changes_requested: last.is_some_and(|last| {
                last.changes_requested || last.decision.as_deref() == Some("CHANGES_REQUESTED")
            }),
            unresolved: last.map_or(0, |last| last.unresolved),
            score: last.and_then(score),
        }
    }

    pub(crate) fn open(&self) -> bool {
        self.state == "open"
    }
}

fn checks(snapshot: &Snapshot) -> Checks {
    let count = |wanted: fn(&Outcome) -> bool| {
        let checks = snapshot.checks.iter();
        checks.filter(|check| wanted(&check.outcome)).count()
    };
    Checks {
        total: snapshot.checks.len(),
        failed: count(|outcome| matches!(outcome, Outcome::Failed(_))),
        pending: count(|outcome| *outcome == Outcome::Pending),
        complete: snapshot.complete,
    }
}

/// The score of the comment written or edited last.
fn score(snapshot: &Snapshot) -> Option<u8> {
    let scored = snapshot.summaries.iter().filter(|one| one.score.is_some());
    // The last of equals wins; GitHub's times sort as text.
    scored
        .max_by_key(|one| one.edited.as_deref().or(one.created.as_deref()))?
        .score
}
