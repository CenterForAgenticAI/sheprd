//! Pure projection of the checkout and chat rail. Only fixed prompts and
//! counts reach the composer. Names from CI and test output are data only.
use serde::{Deserialize, Serialize};
use sheprd_chat_protocol::{RailComponent, RailTone, Transcript};
use sheprd_github::pull_request::{
    MergeMethod, MergeState, Outcome, PullRequest, ReviewDecision, State,
};
use std::hash::{DefaultHasher, Hash, Hasher};

/// An in-session dismissal key, independent of display order and elapsed time.
pub fn revision(value: impl Hash) -> u64 {
    let mut hash = DefaultHasher::new();
    value.hash(&mut hash);
    hash.finish()
}

/// An opaque join key. The projector never needs the chat socket name on the wire.
pub fn rail_key(endpoint: &sheprd_chat_protocol::EndpointId) -> String {
    format!("{:016x}", revision(endpoint.as_str()))
}

/// The structured checks list written by chat rail run. Never use a
/// panel's action or any test output as a suggested prompt.
pub fn failed_tests(transcript: &Transcript) -> Option<u64> {
    let mut failed = Vec::new();
    for panel in transcript.rail_panels.iter().chain(
        transcript
            .worktree_rail_panels
            .iter()
            .map(|item| &item.panel),
    ) {
        for component in &panel.body {
            if let RailComponent::List {
                id: Some(id),
                items,
            } = component
                && id == "checks"
            {
                for item in items.iter().filter(|row| row.dot == RailTone::Danger) {
                    failed.push((&panel.id, &item.title, &item.value, &item.subtitle));
                }
            }
        }
    }
    (!failed.is_empty()).then(|| revision(failed))
}

pub fn ready(pr: &PullRequest) -> bool {
    pr.state == State::Open
        && !pr.is_draft
        && pr.merge_state_status == MergeState::Clean
        && matches!(pr.checks_outcome(), None | Some(Outcome::Passed))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrFacts {
    pub revision: u64,
    pub number: u64,
    conflicts: bool,
    failed: Option<u64>,
    passed: bool,
    /// Checks still run and none failed yet.
    #[serde(default)]
    pending: bool,
    requested: bool,
    behind: bool,
    main: bool,
    ready: bool,
    /// The command that merges it while it is ready ([`merge_line`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    merge: Option<String>,
}

/// Opens Sheprd's own dialog that deletes the chat's worktree: the person
/// confirms there, so the command alone removes nothing.
pub const CLEANUP_LINE: &str = "sheprd worktree delete";

/// The `gh` command that merges `pr`, only at the commit its checks passed
/// on: with the first method its repository allows, as the rail's Merge now
/// does, or into its merge queue. `None` when `gh` may not reach it, it is
/// stacked, or its commit or methods are not known, so the agent is asked.
fn merge_line(pr: &PullRequest) -> Option<String> {
    let pull = sheprd_chat_protocol::PullRequest::parse(&pr.url)?;
    let head = &pr.head_ref_oid;
    let hex = head.len() >= 40 && head.bytes().all(|b| b.is_ascii_hexdigit());
    if !hex || pr.stack().is_some() {
        return None;
    }
    let method = if pr.merge_queue {
        ""
    } else {
        match pr.merge_methods.first()? {
            MergeMethod::Merge => " --merge",
            MergeMethod::Squash => " --squash",
            MergeMethod::Rebase => " --rebase",
        }
    };
    Some(format!(
        "gh pr merge {} --repo {}{method} --match-head-commit {head}",
        pull.number, pull.repo
    ))
}

impl PrFacts {
    pub fn of(pr: &PullRequest) -> Option<Self> {
        if pr.state != State::Open {
            return None;
        }
        let mut failures: Vec<_> = pr
            .check_details()
            .filter(|check| {
                check.outcome == Outcome::Failed
                    && check.stopped != Some(sheprd_github::pull_request::Stopped::Cancelled)
            })
            .map(|check| (check.name, check.job))
            .collect();
        failures.sort_unstable();
        let ready = ready(pr) && pr.review_decision != ReviewDecision::ReviewRequired;
        Some(Self {
            revision: revision((&pr.url, &pr.head_ref_oid)),
            number: pr.number,
            conflicts: pr.merge_state_status == MergeState::Dirty,
            failed: (!failures.is_empty()).then(|| revision(failures)),
            passed: pr.checks_outcome() == Some(Outcome::Passed),
            pending: pr.checks_outcome() == Some(Outcome::Pending),
            requested: pr.review_decision == ReviewDecision::ChangesRequested,
            behind: pr.merge_state_status == MergeState::Behind,
            main: pr.base_ref_name == "main",
            ready,
            merge: ready.then(|| merge_line(pr)).flatten(),
        })
    }
}

/// Extra facts belonging to one attached chat, keyed by ACP endpoint.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RailFacts {
    #[serde(skip)]
    pub tests: Option<u64>,
    pub clean_merged: Option<u64>,
    /// PR revision, number of open findings and their fingerprint.
    pub issues: Option<(u64, usize, u64)>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recommendations {
    pub hints: Vec<Hint>,
    pub passed: bool,
    /// The open pull request's checks still run: Auto waits for them.
    #[serde(skip)]
    pub pending: bool,
    /// The open pull request's number, which turns Auto on by default.
    #[serde(skip)]
    pub pull_request: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hint {
    pub key: String,
    pub label: String,
    pub shortcut: Option<String>,
    /// The command following it runs, in place of prompting the agent, in a
    /// chat that runs commands (`Transcript::runs_commands`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<String>,
    /// What following it does, which Auto goes by.
    #[serde(skip)]
    pub step: Step,
}

/// Work an agent can do on its own, or one of the last steps, which stay
/// the person's to take.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Step {
    #[default]
    Work,
    /// Merging the ready pull request.
    Merge,
    /// Removing the merged worktree.
    Cleanup,
}

#[derive(Default)]
pub struct Checkout {
    pub pr: Option<PrFacts>,
    pub cleanup: Option<u64>,
    pub unpublished: bool,
    pub dirty: bool,
}

impl Checkout {
    pub fn suggest(&self, rail: &RailFacts) -> Recommendations {
        let mut hints = Vec::new();
        let head = self.pr.as_ref().map(|pr| pr.revision);
        let mut add = |label: &str, shortcut: Option<&str>, detail: Option<u64>, step: Step| {
            if hints.len() < sheprd_chat_protocol::next_step::MAX_NEXT_STEPS {
                hints.push(Hint {
                    key: format!("{:016x}", revision((head, label, detail))),
                    label: label.to_owned(),
                    shortcut: shortcut.map(str::to_owned),
                    run: match step {
                        Step::Work => None,
                        Step::Merge => self.pr.as_ref().and_then(|pr| pr.merge.clone()),
                        Step::Cleanup => Some(CLEANUP_LINE.to_owned()),
                    },
                    step,
                });
            }
        };
        let mut blocked = rail.tests.is_some();
        if let Some(pr) = &self.pr {
            if pr.conflicts {
                add("Resolve conflicts", None, None, Step::Work);
            }
            if pr.failed.is_some() {
                add("Fix CI", Some("Fix CI"), pr.failed, Step::Work);
            }
            blocked |= pr.conflicts || pr.failed.is_some() || pr.requested || pr.behind;
        }
        if rail.tests.is_some() {
            add("Fix failing tests", None, rail.tests, Step::Work);
        }
        if let Some(pr) = &self.pr {
            if let Some((rev, count, id)) = rail.issues
                && rev == pr.revision
                && count > 0
            {
                let noun = if count == 1 { "issue" } else { "issues" };
                add(
                    &format!("Address {count} review {noun}"),
                    None,
                    Some(id),
                    Step::Work,
                );
                blocked = true;
            } else if pr.requested {
                add("Address review feedback", None, None, Step::Work);
            }
            if pr.behind {
                if pr.main {
                    add("Merge main", Some("Merge main"), None, Step::Work);
                } else {
                    add("Update from the PR base branch", None, None, Step::Work);
                }
            }
            if !blocked && pr.ready && !self.dirty {
                add(&format!("Merge PR #{}", pr.number), None, None, Step::Merge);
            }
        } else if !blocked && self.unpublished {
            if self.dirty {
                add("Commit and open a PR", Some("Commit"), None, Step::Work);
            } else {
                add("Open a PR", None, None, Step::Work);
            }
            add("Review changes", None, None, Step::Work);
        } else if !blocked && self.cleanup.is_some() && !self.dirty {
            add("Clean up worktree", None, self.cleanup, Step::Cleanup);
        }
        Recommendations {
            hints,
            passed: self.pr.as_ref().is_some_and(|pr| pr.passed),
            pending: self.pr.as_ref().is_some_and(|pr| pr.pending),
            pull_request: self.pr.as_ref().map(|pr| pr.number),
        }
    }
}
