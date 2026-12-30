//! Alerts the user asked for by hand: "Alert Me When Finished" on an agent,
//! or on a workspace for every agent in it. Unlike a notification, which
//! passes, a finished alert stays on a card until the user opens or dismisses
//! it, across restarts, so one of many agents is not lost track of.
//!
//! An alert is for one finish. It waits until its target has worked and then
//! rested for [`SETTLE`], so the moment between two turns is no finish. An
//! agent that asks something has not finished. Because it was asked for, a
//! mute, quiet hours, or notifications being off do not hold it back.
//!
//! Alerts belong to this client, like mutes, and are shared by its windows.

mod error;
mod notice;
mod watch;

pub(crate) use error::Error;

use crate::state_file;
use gpui::{App, Global};
use serde::{Deserialize, Serialize};
use std::{
    cell::Cell,
    path::PathBuf,
    time::{Duration, Instant},
};

/// Alerts kept, waiting and finished; the oldest go first beyond this.
const MAX_ALERTS: usize = 64;
/// Bytes in each saved field.
const MAX_FIELD_BYTES: usize = 1024;
/// Room for the most alerts, each of 8 fields whose escapes at most double it.
const MAX_FILE_BYTES: u64 = (MAX_ALERTS * (2 * 8 * MAX_FIELD_BYTES + 256) + 64) as u64;
const FILE: &str = "finish-alerts.json";
/// How long the target rests before it counts as finished.
const SETTLE: Duration = Duration::from_secs(2);
/// How long the target is gone before its waiting alert is forgotten: a list
/// read as a host connects may not show everything yet.
const FORGET_AFTER: Duration = Duration::from_secs(10);
/// The longest between two readings that still count as one stretch. A window
/// reads several times a second, so a longer gap means that the host did not
/// answer, and the target may have done anything meanwhile. Timed rather than
/// reset by the window that cannot read it, as another window may.
const MAX_GAP: Duration = Duration::from_secs(1);

/// What an alert waits for, on the device `endpoint`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub(crate) struct Target {
    pub(crate) endpoint: String,
    pub(crate) what: What,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum What {
    /// One agent, by the key favorites name it by.
    Agent(String),
    /// Every agent in a workspace, by the workspace's ID.
    Space(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum State {
    /// Waiting for the target to start working.
    Armed,
    /// Waiting for the target, seen working, to rest.
    Working,
    Finished,
}

/// What a window sees of an alert's target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Seen {
    /// Working, or waiting for the user in the middle of its work.
    Busy,
    Resting,
    /// Closed, or not restored by a daemon that restarted.
    Gone,
}

/// An unbroken stretch of the same reading.
#[derive(Clone, Copy, Debug)]
struct Stretch {
    seen: Seen,
    since: Instant,
    last: Instant,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Alert {
    target: Target,
    /// The Herdr 1 daemon process the target runs in, whose IDs mean nothing
    /// in another; `None` for one the app keeps.
    boot: Option<String>,
    /// The agent's pane or terminal, to tell an agent that exited from one
    /// whose pane was closed.
    pane: Option<String>,
    workspace: String,
    /// What the card calls it, and the line under that.
    title: String,
    detail: String,
    state: State,
    /// What the windows see, and for how long. In a cell, as it is noted
    /// on every tick without telling the app that its alerts changed.
    #[serde(skip)]
    seen: Cell<Option<Stretch>>,
}

impl Alert {
    fn valid(&self) -> bool {
        let (What::Agent(id) | What::Space(id)) = &self.target.what;
        !self.target.endpoint.is_empty()
            && !id.is_empty()
            && [
                &self.target.endpoint,
                id,
                &self.workspace,
                &self.title,
                &self.detail,
            ]
            .into_iter()
            .chain(&self.boot)
            .chain(&self.pane)
            .all(|field| field.len() <= MAX_FIELD_BYTES && !field.chars().any(char::is_control))
    }

    /// Notes what a window saw at `now`, and returns what that changes.
    fn note(&self, seen: Seen, now: Instant) -> Option<Change> {
        let since = match self.seen.get() {
            Some(stretch)
                if stretch.seen == seen
                    && now.saturating_duration_since(stretch.last) <= MAX_GAP =>
            {
                stretch.since
            }
            _ => now,
        };
        self.seen.set(Some(Stretch {
            seen,
            since,
            last: now,
        }));
        let held = now.saturating_duration_since(since);
        match (self.state, seen) {
            (State::Armed, Seen::Busy) => Some(Change::Started),
            (State::Working, Seen::Resting) if held >= SETTLE => Some(Change::Finished),
            (State::Armed | State::Working, Seen::Gone) if held >= FORGET_AFTER => {
                Some(Change::Forgotten)
            }
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Change {
    Started,
    Finished,
    Forgotten,
}

#[derive(Default, Serialize, Deserialize)]
struct Saved {
    alerts: Vec<Alert>,
}

fn parse(bytes: &[u8]) -> Result<Saved, Error> {
    let saved: Saved = serde_json::from_slice(bytes)?;
    if saved.alerts.len() > MAX_ALERTS || !saved.alerts.iter().all(Alert::valid) {
        return Err(Error::Invalid);
    }
    Ok(saved)
}

/// The app's alerts, the oldest first.
#[derive(Default)]
pub(crate) struct FinishAlerts {
    alerts: Vec<Alert>,
    writer: Option<state_file::Writer<Saved>>,
}

impl Global for FinishAlerts {}

impl FinishAlerts {
    /// Called before starting GPUI. A missing or damaged file starts empty.
    pub(crate) fn load() -> Self {
        Self::at(crate::preferences::state_dir().map(|dir| dir.join(FILE)))
    }

    fn at(path: Option<PathBuf>) -> Self {
        let Some(path) = path else {
            return Self::default();
        };
        let saved = state_file::read(&path, MAX_FILE_BYTES)
            .and_then(|bytes| {
                bytes
                    .as_deref()
                    .map_or(Ok(Saved::default()), |bytes| Ok(parse(bytes)?))
            })
            .unwrap_or_else(|error| {
                tracing::warn!(%error, "Cannot restore finish alerts");
                Saved::default()
            });
        let writer = state_file::Writer::start("finish-alerts", path)
            .inspect_err(|error| tracing::warn!(%error, "Cannot start the finish alerts worker"))
            .ok();
        Self {
            alerts: saved.alerts,
            writer,
        }
    }

    pub(crate) fn install(self, cx: &mut App) {
        cx.set_global(self);
        cx.on_app_quit(|cx| {
            let writer = cx.global_mut::<Self>().writer.take();
            cx.background_executor().spawn(async move {
                if let Some(writer) = writer {
                    writer.finish();
                }
            })
        })
        .detach();
    }

    /// Changes the alerts, saves them, and redraws every window.
    fn update(cx: &mut App, change: impl FnOnce(&mut Vec<Alert>)) {
        if !cx.has_global::<Self>() {
            cx.set_global(Self::default());
        }
        let this = cx.global_mut::<Self>();
        change(&mut this.alerts);
        if let Some(writer) = &this.writer {
            writer.save(Saved {
                alerts: this.alerts.clone(),
            });
        }
        cx.refresh_windows();
    }

    fn all(cx: &App) -> &[Alert] {
        cx.try_global::<Self>().map_or(&[], |this| &this.alerts)
    }

    /// The finished alerts, the latest first.
    fn finished(cx: &App) -> impl Iterator<Item = &Alert> {
        Self::all(cx)
            .iter()
            .rev()
            .filter(|alert| alert.state == State::Finished)
    }

    /// Whether an alert waits for `target` to finish.
    pub(crate) fn waits(cx: &App, target: &Target) -> bool {
        Self::all(cx)
            .iter()
            .any(|alert| alert.target == *target && alert.state != State::Finished)
    }

    /// Adds `alert` in place of an older one for its target. Returns whether
    /// it could be kept.
    fn arm(cx: &mut App, alert: Alert) -> bool {
        if !alert.valid() {
            return false;
        }
        Self::update(cx, |alerts| {
            alerts.retain(|old| old.target != alert.target);
            alerts.push(alert);
            let excess = alerts.len().saturating_sub(MAX_ALERTS);
            alerts.drain(..excess);
        });
        true
    }

    /// Cancels the alert for `target`, or dismisses it once finished.
    pub(crate) fn remove(cx: &mut App, target: &Target) {
        if Self::all(cx).iter().any(|alert| alert.target == *target) {
            Self::update(cx, |alerts| alerts.retain(|alert| alert.target != *target));
        }
    }

    /// Dismisses every finished alert; the waiting ones stay.
    fn clear_finished(cx: &mut App) {
        Self::update(cx, |alerts| {
            alerts.retain(|alert| alert.state != State::Finished)
        });
    }

    /// Carries out what a window saw. An alert that finishes moves to the
    /// end, so the card lists the latest first.
    fn apply(cx: &mut App, changes: &[(Target, Change)]) {
        Self::update(cx, |alerts| {
            for (target, change) in changes {
                let Some(index) = alerts.iter().position(|alert| alert.target == *target) else {
                    continue;
                };
                match change {
                    Change::Started => alerts[index].state = State::Working,
                    Change::Finished => {
                        let mut alert = alerts.remove(index);
                        alert.state = State::Finished;
                        alerts.push(alert);
                    }
                    Change::Forgotten => {
                        alerts.remove(index);
                    }
                }
            }
        });
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
