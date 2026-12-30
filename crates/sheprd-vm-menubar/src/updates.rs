//! Keeping the standalone app current: what the updater is doing in the words
//! the windows show, when an update may restart the app, and a note across that
//! restart. The checks, download, and swap are `sheprd-updater`'s.
//!
//! The app is what agents connect through, so restarting it takes their turns
//! away. An update the person did not ask for waits until nobody would notice.

use crate::{model::BrokerSnapshot, names, prefs::replace};
use serde::{Deserialize, Serialize};
use sheprd_machine_broker_client::protocol::{MachineInfo, MachineState};
use sheprd_updater::{
    APP_VERSION, Change, Disabled, Placement, Product, State, Updater, is_newer, is_release,
    note_changes, release_page_of,
};
use std::{
    cell::RefCell,
    fs,
    path::{Path, PathBuf},
};

/// File name of the note a restart leaves for the version after it.
const NOTE_NAME: &str = "vm-app-update.json";

/// A release the person can move to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    pub version: String,
    pub changes: Vec<Change>,
}

impl Offer {
    /// Where all of its changes are listed.
    pub fn page(&self) -> String {
        release_page_of(Product::Vm, &self.version)
    }
}

/// What the windows show about updates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    /// Updates arrive with Sheprd, which this copy is part of.
    Bundled,
    /// Runs from a disk image, or where macOS put it until it is moved.
    ReadOnly,
    /// This copy cannot update itself, and why.
    Off(String),
    Checking,
    Current,
    Available(Offer),
    Downloading {
        received: u64,
        total: u64,
    },
    /// Downloaded, and held until restarting harms nothing.
    Waiting {
        reason: String,
        /// Whether the person already asked, so there is nothing to press.
        asked: bool,
    },
    Installing,
    Failed(String),
    /// Could not look for updates, and why. Nothing was on offer, so this is
    /// no news: an app that starts offline is not one that failed.
    Unchecked(String),
    /// The restart before this one brought this version.
    Updated,
}

/// What a restart tells the version after it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Note {
    /// The version that wrote it.
    from: String,
    /// Whether the app had a window open, to open one again.
    window: bool,
}

impl Note {
    /// Reads the note at `path` once.
    fn take(path: &Path) -> Option<Self> {
        let bytes = fs::read(path).ok()?;
        if let Err(error) = fs::remove_file(path) {
            tracing::warn!(%error, "Cannot remove the note of an update");
        }
        serde_json::from_slice(&bytes).ok()
    }

    /// What became of the update, seen from `version`.
    fn outcome(&self, version: &str) -> Status {
        if is_newer(version, &self.from) {
            Status::Updated
        } else {
            Status::Failed("The new version could not be put in place.".to_owned())
        }
    }
}

struct Inner {
    updater: Updater,
    /// The person pressed Update, so it may interrupt agents.
    asked: bool,
    /// Automatic updates rest until the person presses Update: they stopped
    /// one, or it failed after a restart and would restart the app forever.
    resting: bool,
    offer: Option<Offer>,
    /// Why a downloaded update is not installed yet.
    held: Option<String>,
    /// Look again once the updater has let go of what was canceled.
    check_again: bool,
    /// How the last update ended, until dismissed.
    outcome: Option<Status>,
    /// The app is quitting to update; whether a window was open.
    restarting: Option<bool>,
}

/// The app's updates. Only the main thread uses it, and never waits on it.
pub struct Updates {
    placement: Placement,
    note: PathBuf,
    /// Whether to open a window again after an update; `None` at other starts.
    reopen: Option<bool>,
    inner: RefCell<Inner>,
}

impl Updates {
    /// Starts looking for updates. `beside` is a file in the app's folder.
    pub fn start(beside: &Path) -> Self {
        let placement = std::env::current_exe()
            .map_or(Placement::Unpackaged, |program| Placement::of(&program));
        let updater = if placement == Placement::Standalone {
            Updater::start_vm()
        } else {
            Updater::default()
        };
        Self::with(placement, updater, beside.with_file_name(NOTE_NAME))
    }

    fn with(placement: Placement, updater: Updater, note: PathBuf) -> Self {
        // Only the copy that updates itself writes one, so only it reads it.
        let left = (placement == Placement::Standalone)
            .then(|| Note::take(&note))
            .flatten();
        let outcome = left.as_ref().map(|left| left.outcome(APP_VERSION));
        Self {
            placement,
            note,
            reopen: left.as_ref().map(|left| left.window),
            inner: RefCell::new(Inner {
                updater,
                asked: false,
                resting: matches!(outcome, Some(Status::Failed(_))),
                offer: None,
                held: None,
                check_again: false,
                outcome,
                restarting: None,
            }),
        }
    }

    /// Whether an update restarted the app, and if so whether it had a window.
    pub fn reopen(&self) -> Option<bool> {
        self.reopen
    }

    pub fn status(&self) -> Status {
        match self.placement {
            Placement::Bundled => return Status::Bundled,
            Placement::ReadOnly => return Status::ReadOnly,
            Placement::Standalone | Placement::Unpackaged => {}
        }
        let inner = self.inner.borrow();
        if inner.restarting.is_some() {
            return Status::Installing;
        }
        let state = inner.updater.state();
        match (&inner.outcome, state) {
            // The offer is the version that failed: trying again takes it.
            (Some(failed @ Status::Failed(_)), State::Available { .. }) => return failed.clone(),
            (Some(outcome), State::Checking | State::Current | State::Idle) => {
                return outcome.clone();
            }
            _ => {}
        }
        match state {
            State::Disabled(_) if !cfg!(target_os = "macos") => {
                Status::Off("Update it the way you installed it.".to_owned())
            }
            State::Disabled(Disabled::LocalBuild) => {
                Status::Off("A local build, which does not update itself.".to_owned())
            }
            State::Disabled(reason) => Status::Off(reason.to_string()),
            // Starting over looks for the release again before it downloads.
            State::Checking if inner.asked => Status::Downloading {
                received: 0,
                total: 0,
            },
            State::Checking | State::Cancelling => Status::Checking,
            State::Idle | State::Current => Status::Current,
            State::Available { version, .. } => Status::Available(match &inner.offer {
                Some(offer) if offer.version == *version => offer.clone(),
                _ => Offer {
                    version: version.clone(),
                    changes: Vec::new(),
                },
            }),
            State::Downloading { received, total } => Status::Downloading {
                received: *received,
                total: *total,
            },
            State::Ready { .. } => match &inner.held {
                Some(reason) => Status::Waiting {
                    reason: reason.clone(),
                    asked: inner.asked,
                },
                None => Status::Installing,
            },
            State::Installing
            | State::Upgrading { .. }
            | State::Restart { .. }
            | State::Restarting
            | State::Homebrew { .. } => Status::Installing,
            State::Error(failure) => {
                let reason = sentence(&failure.to_string());
                if inner.offer.is_some() {
                    Status::Failed(reason)
                } else {
                    Status::Unchecked(reason)
                }
            }
        }
    }

    /// The version on offer and what it changes, for the sheet.
    pub fn offer(&self) -> Option<Offer> {
        self.inner.borrow().offer.clone()
    }

    pub fn check(&self) {
        let mut inner = self.inner.borrow_mut();
        inner.outcome = None;
        inner.updater.check();
    }

    /// Updates now, as the person asked in the sheet, which says what that
    /// costs. After a failure it starts over.
    pub fn update(&self) {
        let mut inner = self.inner.borrow_mut();
        inner.asked = true;
        inner.resting = false;
        inner.outcome = None;
        match inner.updater.state() {
            State::Available { .. } => inner.updater.download(),
            // `advance` installs it once nothing would be cut short.
            State::Ready { .. } => {}
            _ => inner.updater.check(),
        }
    }

    /// Stops a download, and offers the update again.
    pub fn stop(&self) {
        let mut inner = self.inner.borrow_mut();
        inner.asked = false;
        inner.resting = true;
        if inner.updater.can_cancel() {
            inner.updater.cancel();
            inner.check_again = true;
        }
    }

    pub fn dismiss(&self) {
        self.inner.borrow_mut().outcome = None;
    }

    /// Moves an update along; called a few times a second. Returns whether the
    /// app must quit now for the new version to take over, once.
    pub fn advance(&self, snapshot: &BrokerSnapshot, quitting: bool, window_open: bool) -> bool {
        let mut inner = self.inner.borrow_mut();
        inner.updater.poll();
        let offered = match inner.updater.state() {
            State::Available { version, notes } => Some((version, notes)),
            _ => None,
        };
        if let Some((version, notes)) = offered
            && inner
                .offer
                .as_ref()
                .is_none_or(|had| had.version != *version)
        {
            let offer = Offer {
                version: version.clone(),
                changes: note_changes(notes),
            };
            inner.offer = Some(offer);
        }
        if inner.check_again && matches!(inner.updater.state(), State::Idle) {
            inner.check_again = false;
            inner.updater.check();
        }
        if quitting || inner.restarting.is_some() {
            return false;
        }
        if matches!(
            inner.updater.state(),
            State::Error(_) | State::Current | State::Disabled(_)
        ) {
            inner.asked = false;
        }
        let automatic = snapshot.prefs.auto_update && !inner.resting;
        inner.held = held(snapshot, inner.asked, automatic);
        if inner.updater.restart_ready() {
            // Something began while the new version was being checked, and that
            // cannot be held for long: start over from the offer.
            if inner.held.is_some() {
                inner.updater.cancel();
                inner.check_again = true;
                return false;
            }
            inner.restarting = Some(window_open);
            return true;
        }
        if inner.asked || automatic {
            match inner.updater.state() {
                State::Available { .. } => inner.updater.download(),
                State::Ready { .. } if inner.held.is_none() => inner.updater.install(),
                _ => {}
            }
        }
        false
    }

    /// The last thing before the app exits: lets the new version take over
    /// when [`Self::advance`] asked for the quit. Any other quit drops it.
    pub fn finish(&self) {
        // AppKit calls this, possibly from within something that holds it.
        let Ok(mut inner) = self.inner.try_borrow_mut() else {
            return;
        };
        let Some(window) = inner.restarting else {
            return;
        };
        let note = Note {
            from: APP_VERSION.to_owned(),
            window,
        };
        let written = serde_json::to_vec(&note)
            .map_err(std::io::Error::from)
            .and_then(|bytes| replace(&self.note, &bytes));
        if let Err(error) = written {
            tracing::warn!(%error, "The next version will not say that it is new");
        }
        if let Err(error) = inner.updater.commit_restart() {
            tracing::error!(%error, "Could not hand over to the new version");
        }
    }
}

/// This version as the person sees it.
pub fn version() -> &'static str {
    if is_release(APP_VERSION) {
        APP_VERSION
    } else {
        "local build"
    }
}

fn names_of<'a>(machines: impl Iterator<Item = &'a MachineInfo>) -> Vec<String> {
    machines.map(|machine| machine.name.clone()).collect()
}

/// Why an update has to wait, if it does. One the person `asked` for waits
/// only for work that a restart would break off half done.
fn held(snapshot: &BrokerSnapshot, asked: bool, automatic: bool) -> Option<String> {
    if !asked && !automatic {
        // Automatic updates were turned off after it was downloaded.
        return Some("Installs when you press Update.".to_owned());
    }
    if let Some(install) = snapshot
        .install
        .as_ref()
        .filter(|install| install.running())
    {
        return Some(format!("Installs once {} is ready.", install.machine));
    }
    let changing =
        names_of(snapshot.machines.iter().filter(|machine| {
            matches!(machine.state, MachineState::Starting | MachineState::Saving)
        }));
    if !changing.is_empty() {
        let are = if changing.len() == 1 { "has" } else { "have" };
        return Some(format!(
            "Installs once {} {are} started or stopped.",
            names::listed(&changing)
        ));
    }
    if asked {
        return None;
    }
    // Without the broker there is no telling who would be interrupted.
    if !snapshot.connected {
        return Some("Installs once your machines are connected.".to_owned());
    }
    let running = names_of(
        snapshot
            .machines
            .iter()
            .filter(|machine| machine.state == MachineState::Running || machine.driver.is_some()),
    );
    if !running.is_empty() {
        let are = if running.len() == 1 { "has" } else { "have" };
        return Some(format!(
            "Installs once {} {are} stopped.",
            names::listed(&running)
        ));
    }
    (snapshot.mcp_http_sessions > 0).then(|| "Installs once no agent is connected.".to_owned())
}

/// What updating now does to the machines and those who use them.
pub fn consequences(snapshot: &BrokerSnapshot) -> Vec<String> {
    let live = || {
        snapshot
            .machines
            .iter()
            .filter(|machine| machine.state == MachineState::Running)
    };
    // Agents reach the machines through this app, unless a service of its own
    // runs them. A connection that ends takes its temporary machines along.
    let cut_off = |machine: &&MachineInfo| snapshot.embedded_broker && machine.driver.is_some();
    let lost = names_of(live().filter(|machine| machine.disposable && cut_off(machine)));
    let kept = names_of(live().filter(|machine| !lost.contains(&machine.name)));
    let mut said = vec![match kept.as_slice() {
        [] => "The app restarts, which takes a few seconds.".to_owned(),
        [only] => format!("The app restarts. {only} keeps running."),
        kept => format!(
            "The app restarts. Your {} machines keep running.",
            kept.len()
        ),
    }];
    if live().any(|machine| cut_off(&machine)) {
        said.push(
            "Every agent using a machine loses its turn and has to ask for it again.".to_owned(),
        );
    }
    if !lost.is_empty() {
        said.push(format!(
            "Temporary machines agents are using can be deleted: {}.",
            names::listed(&lost)
        ));
    }
    said
}

fn sentence(text: &str) -> String {
    let text = text.trim();
    if text.ends_with(['.', '!', '?']) {
        text.to_owned()
    } else {
        format!("{text}.")
    }
}

#[cfg(test)]
mod tests;
