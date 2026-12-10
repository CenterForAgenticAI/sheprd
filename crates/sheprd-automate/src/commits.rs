//! `sheprd.on_commit`: reading the commit each open space is on, and deciding
//! when a new one has settled long enough to fire on.
//!
//! The daemon polls rather than installing Git hooks, so a user's repository
//! is never changed. Agents often commit in bursts, so a trigger waits for the
//! head to stay put for its debounce, then fires once on the newest commit; a
//! commit that lands before that restarts the wait. A head the trigger already
//! fired on, or the one it saw when it first looked at a space, never fires.

use crate::store::Store;
use sheprd_automation::{CommitEvent, SpaceValues, report::CommitRange};
use std::{collections::HashMap, path::Path};

/// How often the daemon asks each open space for its head.
pub const POLL_SECONDS: i64 = 10;

/// The commit a space is on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Head {
    pub sha: String,
    /// First line of the message; untrusted.
    pub subject: String,
    /// First parent; empty for a root commit.
    pub parent: String,
}

/// The commit `dir` is on, or its branch's upstream for [`CommitEvent::Push`];
/// `None` outside Git, on an unborn branch, or with no upstream.
pub fn head(dir: &Path, on: CommitEvent) -> Option<Head> {
    at(dir, rev(on))
}

fn rev(on: CommitEvent) -> &'static str {
    match on {
        CommitEvent::Commit => "HEAD",
        CommitEvent::Push => "@{upstream}",
    }
}

/// Commit `rev` of the repository at `dir`.
fn at(dir: &Path, rev: &str) -> Option<Head> {
    let output = sheprd_client::new_command("git")
        .arg("-C")
        .arg(dir)
        .args(["log", "-1", "--format=%H%x00%P%x00%s", rev, "--"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    parse_log(&String::from_utf8_lossy(&output.stdout))
}

/// Fills `space`'s `head`, `subject` and `since` (`head`'s parent) from its
/// checkout; leaves them empty when it has none.
pub fn fill(space: &mut SpaceValues, on: CommitEvent) {
    let found = (!space.path.is_empty())
        .then(|| head(Path::new(&space.path), on))
        .flatten()
        .unwrap_or_default();
    space.head = found.sha;
    space.subject = found.subject;
    space.since = found.parent;
}

/// For a pass of an `on_commit` run: the commit the daemon saw settle and
/// where its review starts (the last commit a run completed on there, else
/// the commit's parent), never the checkout as it is now, which may have
/// moved on since.
pub fn stamp(space: &mut SpaceValues, range: &CommitRange) {
    // A run's input can come from `run-now` too: only a commit id reaches git.
    if !is_sha(&range.head) {
        return;
    }
    let found = (!space.path.is_empty())
        .then(|| at(Path::new(&space.path), &range.head))
        .flatten()
        .unwrap_or_default();
    space.head = range.head.clone();
    space.subject = found.subject;
    space.since = if !is_sha(&range.since) {
        found.parent
    } else {
        range.since.clone()
    };
}

/// The checkout `dir` belongs to and the commit it is on as `on` sees it:
/// one cheap `git rev-parse` per space and poll. Terminals in a checkout's
/// subfolders map to the same checkout, so it is watched once.
pub fn tip(dir: &Path, on: CommitEvent) -> Option<(String, String)> {
    let output = sheprd_client::new_command("git")
        .arg("-C")
        .arg(dir)
        .args(["rev-parse", "--show-toplevel", rev(on)])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let mut lines = text.lines();
    let top = lines.next()?.trim();
    let sha = lines.next()?.trim();
    (!top.is_empty() && sha.len() >= 7 && sha.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| (top.to_owned(), sha.to_owned()))
}

/// Stamps a pass of `on_commit` trigger `trigger` of `script`: from the
/// commit the daemon saw settle when it started the run, else (started by
/// hand) from the checkout's commit now, with `since` the last commit a run
/// completed on there. Answers the checkout the review is kept under, `None`
/// when the space has no commit to review.
pub fn stamp_pass(
    store: &Store,
    script: &str,
    trigger: usize,
    on: CommitEvent,
    commit: Option<&CommitRange>,
    space: &mut SpaceValues,
) -> Option<String> {
    let (checkout, _) = tip(Path::new(&space.path), on)?;
    match commit {
        Some(range) => stamp(space, range),
        None => {
            fill(space, on);
            if let Ok(Some(reviewed)) = store.reviewed_commit(script, trigger, &checkout)
                && is_sha(&reviewed)
                && reviewed != space.head
            {
                space.since = reviewed;
            }
        }
    }
    (!space.head.is_empty()).then_some(checkout)
}

/// A full or abbreviated hexadecimal commit id.
pub fn is_sha(text: &str) -> bool {
    (7..=64).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_hexdigit())
}

fn parse_log(text: &str) -> Option<Head> {
    let mut parts = text.trim_end_matches(['\n', '\r']).splitn(3, '\0');
    let sha = parts.next()?.trim();
    if sha.len() < 7 || !sha.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let parent = parts
        .next()
        .unwrap_or_default()
        .split_whitespace()
        .next()
        .unwrap_or_default();
    Some(Head {
        sha: sha.to_owned(),
        parent: parent.to_owned(),
        subject: parts.next().unwrap_or_default().trim().to_owned(),
    })
}

/// What one trigger has seen of one space.
#[derive(Clone, Debug, Default)]
struct Seen {
    /// The head now, and since when it has been the head.
    sha: String,
    since: i64,
}

/// Debounce state for every `(script, trigger, space)`; kept in memory, as the
/// commits a trigger fired on are kept in the store.
#[derive(Debug, Default)]
pub struct Watch {
    seen: HashMap<(String, usize, String), Seen>,
}

/// What [`Watch::observe`] decides for one space's head.
#[derive(Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Nothing new, or still within the debounce.
    Wait,
    /// The head settled on a commit the trigger has not fired on.
    Fire,
}

impl Watch {
    /// Records that `space`'s head is `sha` at `now` for trigger `index` of
    /// `script`, and says whether to fire. `fired` is the commit the trigger
    /// last fired on in this space, from the store. The first look at a space
    /// only records its head, so turning a trigger on does not review the
    /// commit a space was already on, unless the trigger fired there before
    /// on another commit: then the head moved while the daemon was away.
    #[allow(clippy::too_many_arguments)]
    pub fn observe(
        &mut self,
        script: &str,
        index: usize,
        space: &str,
        sha: &str,
        fired: Option<&str>,
        debounce: u64,
        now: i64,
    ) -> Verdict {
        let key = (script.to_owned(), index, space.to_owned());
        let Some(seen) = self.seen.get_mut(&key) else {
            self.seen.insert(
                key,
                Seen {
                    sha: sha.to_owned(),
                    // `i64::MAX` never settles: only a later commit can fire.
                    since: match fired {
                        Some(fired) if fired != sha => now,
                        _ => i64::MAX,
                    },
                },
            );
            return Verdict::Wait;
        };
        if seen.sha != sha {
            seen.sha = sha.to_owned();
            seen.since = now;
            return Verdict::Wait;
        }
        let settled = now.saturating_sub(seen.since) >= i64::try_from(debounce).unwrap_or(i64::MAX);
        if settled && fired != Some(sha) {
            Verdict::Fire
        } else {
            Verdict::Wait
        }
    }

    /// Forgets spaces that are no longer open, and scripts no longer loaded.
    pub fn retain(&mut self, mut keep: impl FnMut(&str, usize, &str) -> bool) {
        self.seen
            .retain(|(script, index, space), _| keep(script, *index, space));
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
