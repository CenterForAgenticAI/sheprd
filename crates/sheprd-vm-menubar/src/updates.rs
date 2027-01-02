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
    APP_VERSION, Change, Disabled, Failure, Placement, Product, State, Updater, is_newer,
    is_release, note_changes, release_page_of,
};
use std::{
    cell::RefCell,
    fmt, fs,
    path::{Path, PathBuf},
    sync::Arc,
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
        hold: Hold,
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

/// What the person lets an update do now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Consent {
    /// What the setting says.
    #[default]
    Setting,
    /// They pressed Update, so it may interrupt agents.
    Asked,
    /// Nothing until they press Update: they stopped one, or it failed after a
    /// restart and would restart the app forever.
    Resting,
}

/// Why a downloaded update is not installed yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Hold {
    /// Automatic updates were turned off, or stopped, after it was downloaded.
    NotAsked,
    /// The broker makes the machine of this name.
    Installing(String),
    /// These start, or are being saved.
    Changing(Vec<String>),
    /// Something the person asked for is under way.
    Busy,
    /// Without the broker there is no telling who would be interrupted.
    Disconnected,
    /// These run.
    Running(Vec<String>),
    /// An agent is connected.
    Agents,
}

impl fmt::Display for Hold {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let have = |machines: &[String]| if machines.len() == 1 { "has" } else { "have" };
        match self {
            Self::NotAsked => formatter.write_str("Installs when you press Update."),
            Self::Installing(machine) => write!(formatter, "Installs once {machine} is ready."),
            Self::Changing(machines) => write!(
                formatter,
                "Installs once {} {} started or stopped.",
                names::listed(machines),
                have(machines)
            ),
            Self::Busy => formatter.write_str("Installs once what you started is done."),
            Self::Disconnected => formatter.write_str("Installs once your machines are connected."),
            Self::Running(machines) => write!(
                formatter,
                "Installs once {} {} stopped.",
                names::listed(machines),
                have(machines)
            ),
            Self::Agents => formatter.write_str("Installs once no agent is connected."),
        }
    }
}

/// What goes on in the app, as an update has to know.
#[derive(Clone, Copy, Debug)]
pub struct Activity<'a> {
    pub snapshot: &'a BrokerSnapshot,
    /// Something the person asked for is under way, in the snapshot or not.
    pub busy: bool,
    pub quitting: bool,
    pub window_open: bool,
}

struct Inner {
    updater: Updater,
    consent: Consent,
    offer: Option<Offer>,
    held: Option<Hold>,
    /// What ended an update the person asked for.
    failure: Option<Failure>,
    /// Look again once the updater has let go of what was canceled.
    check_again: bool,
    /// How the last update ended, until dismissed.
    outcome: Option<Status>,
    /// The app is quitting to update; whether a window was open.
    restarting: Option<bool>,
}

/// Keeps an SSH installation safe from update restarts, even if its window closes.
#[must_use = "keep the hold until the remote installation finishes"]
pub struct RemoteInstallHold {
    _lease: Arc<()>,
}

/// The app's updates. Only the main thread uses it, and never waits on it.
pub struct Updates {
    placement: Placement,
    note: PathBuf,
    /// Whether to open a window again after an update; `None` at other starts.
    reopen: Option<bool>,
    inner: RefCell<Inner>,
    // Only the UI acquires holds. Workers can only release them.
    remote_installs: Arc<()>,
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
            remote_installs: Arc::new(()),
            inner: RefCell::new(Inner {
                updater,
                consent: match outcome {
                    Some(Status::Failed(_)) => Consent::Resting,
                    _ => Consent::Setting,
                },
                offer: None,
                held: None,
                failure: None,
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
            State::Checking if inner.consent == Consent::Asked => Status::Downloading {
                received: 0,
                total: 0,
            },
            // Looking again takes nothing away.
            State::Checking if let Some(offer) = &inner.offer => Status::Available(offer.clone()),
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
                Some(hold) => Status::Waiting {
                    hold: hold.clone(),
                    asked: inner.consent == Consent::Asked,
                },
                None => Status::Installing,
            },
            State::Installing
            | State::Upgrading { .. }
            | State::Restart { .. }
            | State::Restarting
            | State::Homebrew { .. } => Status::Installing,
            State::Error(failure) => after_error(
                sentence(&failure.to_string()),
                inner.offer.as_ref(),
                inner.updater.check_failed() && inner.failure.as_ref() != Some(failure),
            ),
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
        inner.consent = Consent::Asked;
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
        inner.consent = Consent::Resting;
        if inner.updater.can_cancel() {
            inner.updater.cancel();
            inner.check_again = true;
        }
    }

    pub fn dismiss(&self) {
        self.inner.borrow_mut().outcome = None;
    }

    /// Acquire before spawning the worker. Once the app has committed to
    /// quitting for an update it is too late to accept another installation.
    pub fn hold_for_remote_install(&self) -> Option<RemoteInstallHold> {
        self.inner
            .borrow()
            .restarting
            .is_none()
            .then(|| RemoteInstallHold {
                _lease: Arc::clone(&self.remote_installs),
            })
    }

    /// Moves an update along; called a few times a second. Returns whether the
    /// app must quit now for the new version to take over, once.
    pub fn advance(&self, mut now: Activity<'_>) -> bool {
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
        if now.quitting || inner.restarting.is_some() {
            return false;
        }
        let ended = match inner.updater.state() {
            State::Error(failure) => Some(Some(failure.clone())),
            State::Current | State::Disabled(_) => Some(None),
            _ => None,
        };
        if let Some(failure) = ended {
            if failure.is_none() {
                inner.offer = None;
            }
            if inner.consent == Consent::Asked {
                inner.consent = Consent::Setting;
                inner.failure = failure;
            }
        }
        now.busy |= Arc::strong_count(&self.remote_installs) > 1;
        inner.held = hold(now, inner.consent);
        if inner.updater.restart_ready() {
            // Something began while the new version was being checked, and that
            // cannot be held for long: start over from the offer.
            if inner.held.is_some() {
                inner.updater.cancel();
                inner.check_again = true;
                return false;
            }
            inner.restarting = Some(now.window_open);
            return true;
        }
        if permitted(now.snapshot, inner.consent) {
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
        self.finish_or(|updater| updater.reopen().map_err(|error| error.to_string()));
    }

    /// `reopen` brings this version back when the new one cannot take over.
    fn finish_or(&self, reopen: impl FnOnce(&Updater) -> Result<(), String>) {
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
        match inner.updater.commit_restart() {
            Ok(true) => return,
            Ok(false) => tracing::error!("The new version was no longer waiting"),
            Err(error) => tracing::error!(%error, "Could not hand over to the new version"),
        }
        // The note is this version's, so it says that the update failed.
        if let Err(error) = reopen(&inner.updater) {
            tracing::error!(%error, "Could not open the app again");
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

/// What an error comes to. Not being able to look again says nothing about
/// the version on `offer`, unless the person had asked for it.
fn after_error(reason: String, offer: Option<&Offer>, only_looked: bool) -> Status {
    match offer {
        Some(offer) if only_looked => Status::Available(offer.clone()),
        Some(_) => Status::Failed(reason),
        None => Status::Unchecked(reason),
    }
}

/// Whether an update may go on by itself or because the person asked.
fn permitted(snapshot: &BrokerSnapshot, consent: Consent) -> bool {
    match consent {
        Consent::Setting => snapshot.prefs.auto_update,
        Consent::Asked => true,
        Consent::Resting => false,
    }
}

/// Why an update has to wait, if it does. One the person asked for waits only
/// for work that a restart would break off half done.
fn hold(now: Activity<'_>, consent: Consent) -> Option<Hold> {
    let snapshot = now.snapshot;
    if !permitted(snapshot, consent) {
        return Some(Hold::NotAsked);
    }
    if let Some(install) = snapshot
        .install
        .as_ref()
        .filter(|install| install.running())
    {
        return Some(Hold::Installing(install.machine.clone()));
    }
    let changing =
        names_of(snapshot.machines.iter().filter(|machine| {
            matches!(machine.state, MachineState::Starting | MachineState::Saving)
        }));
    if !changing.is_empty() {
        return Some(Hold::Changing(changing));
    }
    if now.busy {
        return Some(Hold::Busy);
    }
    if consent == Consent::Asked {
        return None;
    }
    if !snapshot.connected {
        return Some(Hold::Disconnected);
    }
    let running = names_of(
        snapshot
            .machines
            .iter()
            .filter(|machine| machine.state == MachineState::Running || machine.driver.is_some()),
    );
    if !running.is_empty() {
        return Some(Hold::Running(running));
    }
    (snapshot.mcp_http_sessions > 0).then_some(Hold::Agents)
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
