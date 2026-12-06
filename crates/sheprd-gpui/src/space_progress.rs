//! Progress agents report on their spaces with `sheprd progress`, drawn on
//! each space's sidebar row by its layout. Kept in memory only: a report
//! does not outlive the app, a finished one lapses after a few seconds, and
//! one nobody updates lapses after half an hour, as its agent may be gone.

use crate::control::protocol::work::{Progress, ProgressState, progress::MAX_LABEL};
use gpui::{App, Global, Task};
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

/// How long a finished report stays on its row.
pub(crate) const DONE_FOR: Duration = Duration::from_secs(8);
/// How long any other report stays without an update.
pub(crate) const STALE_AFTER: Duration = Duration::from_secs(30 * 60);
/// Most spaces showing progress at once; the oldest report goes first.
const MAX_SPACES: usize = 256;

struct Entry {
    progress: Progress,
    at: Instant,
    until: Instant,
}

/// Reports by host (the endpoint's ID, as worktree notes key theirs) and
/// workspace ID.
#[derive(Default)]
pub(crate) struct SpaceProgress {
    hosts: HashMap<String, HashMap<String, Entry>>,
    /// The one pending redraw, for the report that lapses first. Replacing
    /// it drops, and so cancels, the timer it held.
    wake: Option<(Instant, Task<()>)>,
}

impl Global for SpaceProgress {}

/// The label an agent sent, made safe to draw: one line free of control and
/// bidirectional formatting characters, at most [`MAX_LABEL`] characters;
/// blank is none.
pub(crate) fn clean_label(label: &str) -> Option<String> {
    let spaced: String = label
        .chars()
        .take(MAX_LABEL * 4)
        .map(|c| if c.is_whitespace() { ' ' } else { c })
        .collect();
    let text = crate::notifications::safe_text(&spaced, MAX_LABEL * 4)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(MAX_LABEL)
        .collect::<String>()
        .trim_end()
        .to_owned();
    (!text.is_empty()).then_some(text)
}

impl SpaceProgress {
    /// The app's reports, or none before any was made.
    pub(crate) fn of(cx: &App) -> Option<&Self> {
        cx.try_global::<Self>()
    }

    /// Runs `f` against the app's reports, notifying every window.
    pub(crate) fn update<R>(cx: &mut App, f: impl FnOnce(&mut Self) -> R) -> R {
        if !cx.has_global::<Self>() {
            cx.set_global(Self::default());
        }
        f(cx.global_mut::<Self>())
    }

    /// What `workspace` on `host` shows at `now`, unless it lapsed.
    pub(crate) fn get(&self, host: &str, workspace: &str, now: Instant) -> Option<&Progress> {
        self.hosts
            .get(host)?
            .get(workspace)
            .filter(|entry| entry.until > now)
            .map(|entry| &entry.progress)
    }

    /// Replaces the report of `workspace` on `host`, or clears it with
    /// `None`, answering how long the new one lasts.
    pub(crate) fn set(
        &mut self,
        host: &str,
        workspace: &str,
        progress: Option<Progress>,
        now: Instant,
    ) -> Option<Duration> {
        self.prune(now);
        let Some(progress) = progress else {
            if let Some(spaces) = self.hosts.get_mut(host) {
                spaces.remove(workspace);
                if spaces.is_empty() {
                    self.hosts.remove(host);
                }
            }
            return None;
        };
        let lasts = match progress.state {
            ProgressState::Done => DONE_FOR,
            _ => STALE_AFTER,
        };
        let known = self
            .hosts
            .get(host)
            .is_some_and(|spaces| spaces.contains_key(workspace));
        if !known && self.len() >= MAX_SPACES {
            self.drop_oldest();
        }
        self.hosts.entry(host.to_owned()).or_default().insert(
            workspace.to_owned(),
            Entry {
                progress,
                at: now,
                until: now + lasts,
            },
        );
        Some(lasts)
    }

    /// Forgets every report that lapsed by `now`.
    pub(crate) fn prune(&mut self, now: Instant) {
        self.hosts.retain(|_, spaces| {
            spaces.retain(|_, entry| entry.until > now);
            !spaces.is_empty()
        });
    }

    /// When the first report lapses, if any shows.
    fn next_lapse(&self) -> Option<Instant> {
        self.hosts
            .values()
            .flat_map(HashMap::values)
            .map(|entry| entry.until)
            .min()
    }

    fn len(&self) -> usize {
        self.hosts.values().map(HashMap::len).sum()
    }

    fn drop_oldest(&mut self) {
        let oldest = self
            .hosts
            .iter()
            .flat_map(|(host, spaces)| {
                spaces
                    .iter()
                    .map(move |(workspace, entry)| (entry.at, host, workspace))
            })
            .min_by_key(|(at, ..)| *at)
            .map(|(_, host, workspace)| (host.clone(), workspace.clone()));
        if let Some((host, workspace)) = oldest {
            self.set(&host, &workspace, None, Instant::now());
        }
    }
}

/// Keeps one timer pending, for the report that lapses first, so every
/// window redraws as it goes; none once nothing shows. Call it after each
/// change to the reports.
pub(crate) fn schedule(cx: &mut App) {
    let Some(all) = SpaceProgress::of(cx) else {
        return;
    };
    let next = all.next_lapse();
    if all.wake.as_ref().map(|(at, _)| *at) == next {
        return;
    }
    let wake = next.map(|at| {
        let task = cx.spawn(async move |cx| {
            let wait = at.saturating_duration_since(Instant::now());
            cx.background_executor().timer(wait).await;
            cx.update(|cx| {
                SpaceProgress::update(cx, |all| {
                    all.wake = None;
                    all.prune(Instant::now());
                });
                schedule(cx);
            });
        });
        (at, task)
    });
    cx.global_mut::<SpaceProgress>().wake = wake;
}

#[cfg(test)]
mod tests;
