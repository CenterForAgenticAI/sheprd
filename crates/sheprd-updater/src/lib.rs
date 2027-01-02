//! Sheprd's update service. Workers own all transport, staging, and process
//! waits; the app drives an [`Updater`] from its UI thread and renders its
//! [`State`]. No GPUI: `scripts/test-updater.py` builds and exercises this
//! crate on its own.

// Tests start fixtures directly; production children use sheprd_client::new_command.
#![cfg_attr(test, allow(clippy::disallowed_methods))]

mod authorize;
mod channel;
mod error;
mod product;
mod progress;
mod quota;
mod reason;
mod schedule;
pub use authorize::Credential;
pub use channel::UpdateChannel;
pub use error::{Error, Result};
pub use error::{quota_exhausted, rate_limit_reset, retry_hint};
pub use product::{Placement, Product};
pub use progress::Progress;
pub use quota::{AnonymousQuota, anonymous_quota};
pub use reason::{Disabled, Failure};
#[cfg(unix)]
mod brew;
#[cfg(unix)]
mod install;
#[cfg(target_os = "linux")]
mod linux;
mod release;
#[cfg(not(unix))]
mod unsupported;
#[cfg(unix)]
pub use install::{HomebrewBundle, Legacy, LegacyBundle};
#[cfg(not(unix))]
use unsupported::brew;
#[cfg(not(any(unix, windows)))]
use unsupported::install;
#[cfg(not(unix))]
pub use unsupported::{HomebrewBundle, Legacy, LegacyBundle};
/// The Windows installer's checks; only its [`windows::Error`] is public,
/// so the app can name each failure in the shown language.
#[cfg(windows)]
pub mod windows;
#[cfg(windows)]
use windows as install;

pub use release::{
    AGENT_TARGETS, Change, ChangeKind, HOST_TARGETS, RELEASES_PAGE, ReleaseChanges, SuiteArchive,
    download_host_agent, download_host_build, download_host_chat, download_host_suite, is_newer,
    is_release, note_changes, release_changes, release_page, release_page_of, vm_install,
};

use std::{
    ffi::OsString,
    process::ExitCode,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender},
    },
    thread,
};

/// The macOS bundle identifier, also the Windows AppUserModelID. The Homebrew
/// relaunch reopens the bundle by it.
pub const APP_ID: &str = "so.pen.herdr-gpui";

#[cfg(sheprd_linked_release)]
#[path = "../../release_version.rs"]
mod release_version;
#[cfg(sheprd_linked_release)]
pub use release_version::VERSION as APP_VERSION;

/// Release builds embed the same calendar version (YYYYMMDD.COUNTER) used for
/// the tag, the bundle, and the downloadable artifacts. Local builds are not
/// releases, so they carry no version the updater or an issue report could
/// act on.
#[cfg(not(sheprd_linked_release))]
pub const APP_VERSION: &str = match option_env!("HERDR_RELEASE_VERSION") {
    Some(version) => version,
    None => "dev",
};

/// The sample release body the QA preview shows, so the notes section can be
/// reviewed without waiting for a real release. Grouped the way several skipped
/// releases are, so the preview exercises the multi-release form too. Shared
/// with the layout test so the two cannot drift.
pub const PREVIEW_NOTES: &str = "## 20260920.2\n\n### Added\n- Release notes are shown before you update.\n\n## 20260920.1\n\n### Fixed\n- A sample fix, so the preview shows several releases grouped.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    Disabled(Disabled),
    Idle,
    Checking,
    Current,
    Available {
        version: String,
        /// GitHub's release notes for this version, shown before updating.
        /// Untrusted text, not covered by the signed manifest.
        notes: String,
    },
    Downloading {
        received: u64,
        total: u64,
    },
    Ready {
        version: String,
    },
    Installing,
    /// Homebrew owns this installation, so Homebrew performs the upgrade.
    Homebrew {
        version: String,
        notes: String,
    },
    Upgrading {
        detail: Progress,
    },
    Restart {
        version: String,
    },
    Restarting,
    Cancelling,
    Error(Failure),
}

impl State {
    fn busy(&self) -> bool {
        matches!(
            self,
            Self::Checking
                | Self::Downloading { .. }
                | Self::Installing
                | Self::Upgrading { .. }
                | Self::Restarting
                | Self::Cancelling
        )
    }
}

#[derive(Clone, Copy)]
enum Operation {
    Check(UpdateChannel),
    Download,
    Install,
    Upgrade,
    Restart,
    Cancel,
}

struct Command {
    generation: u64,
    operation: Operation,
}

struct Mailbox {
    generation: u64,
    state: State,
    restart: Option<RestartGuard>,
    /// The upgraded app is already starting; this one only has to quit.
    relaunched: bool,
}

enum Prepared {
    Standalone(install::Prepared),
    #[cfg(target_os = "linux")]
    Package(linux::Prepared),
}

enum Restart {
    Homebrew,
    #[cfg(target_os = "linux")]
    Package(std::path::PathBuf),
}

enum RestartGuard {
    Standalone(install::RestartGuard),
    #[cfg(target_os = "linux")]
    Package(linux::RestartGuard),
}

impl RestartGuard {
    fn commit(&mut self) -> Result<()> {
        match self {
            Self::Standalone(guard) => guard.commit(),
            #[cfg(target_os = "linux")]
            Self::Package(guard) => guard.commit(),
        }
    }
}

impl Restart {
    fn launch(&self) -> Result<Option<RestartGuard>> {
        match self {
            Self::Homebrew => brew::relaunch(&cask().ok_or(Error::MissingCask)?).map(|()| None),
            #[cfg(target_os = "linux")]
            Self::Package(executable) => {
                linux::relaunch(executable).map(|guard| Some(RestartGuard::Package(guard)))
            }
        }
    }
}

fn installation_format(product: Product, cancel: &AtomicBool) -> Result<release::Format> {
    if product == Product::Vm {
        return Ok(release::Format::Vm);
    }
    #[cfg(target_os = "linux")]
    {
        Ok(linux::detect(cancel)?.map_or(release::Format::Archive, |package| package.format))
    }
    #[cfg(windows)]
    {
        let _ = cancel;
        Ok(release::Format::Installer)
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        let _ = cancel;
        Ok(release::Format::Archive)
    }
}

fn prepare(
    product: Product,
    offer: &release::Offer,
    cancel: &AtomicBool,
    progress: impl FnMut(u64, u64),
) -> Result<Prepared> {
    #[cfg(target_os = "linux")]
    if let Some(package) = linux::detect(cancel)? {
        return linux::prepare(package, offer, cancel, progress).map(Prepared::Package);
    }
    install::prepare(product, offer, cancel, progress).map(Prepared::Standalone)
}

pub struct Updater {
    product: Product,
    state: State,
    commands: Option<SyncSender<Command>>,
    cancelled: Arc<AtomicBool>,
    stopped: Arc<AtomicBool>,
    mailbox: Arc<Mutex<Option<Mailbox>>>,
    generation: u64,
    restart: Option<RestartGuard>,
    relaunched: bool,
    committed: bool,
    next_check: schedule::Schedule,
    /// What the state is about.
    last: Option<Operation>,
    auto_update: bool,
    channel: UpdateChannel,
    /// The channel of the last queued check, which produced any current offer.
    checked: UpdateChannel,
    latest_version: Option<String>,
    /// A password sent for the install, on its way to the install helper.
    authorizer: authorize::Authorizer,
}

impl Default for Updater {
    fn default() -> Self {
        Self {
            product: Product::Sheprd,
            state: State::Disabled(Disabled::LocalBuild),
            commands: None,
            cancelled: Arc::new(AtomicBool::new(false)),
            stopped: Arc::new(AtomicBool::new(false)),
            mailbox: Arc::new(Mutex::new(None)),
            generation: 0,
            restart: None,
            relaunched: false,
            committed: false,
            next_check: schedule::Schedule::new(Product::Sheprd),
            last: None,
            auto_update: false,
            channel: UpdateChannel::default(),
            checked: UpdateChannel::default(),
            latest_version: None,
            authorizer: authorize::Authorizer::default(),
        }
    }
}

impl Updater {
    /// Additional windows never run a second update worker: two workers could
    /// stage and restart the same installation at once.
    pub fn secondary() -> Self {
        let mut updater = Self::default();
        updater.state = State::Disabled(Disabled::Secondary);
        updater
    }

    pub fn start(channel: UpdateChannel) -> Self {
        Self::start_for(Product::Sheprd, channel)
    }

    /// The updater of a standalone `Sheprd VM.app`. Its releases have no
    /// channels.
    pub fn start_vm() -> Self {
        Self::start_for(Product::Vm, UpdateChannel::Stable)
    }

    fn start_for(product: Product, channel: UpdateChannel) -> Self {
        let mut updater = Self::default();
        updater.product = product;
        updater.next_check = schedule::Schedule::new(product);
        updater.channel = channel;
        if cfg!(feature = "mas") {
            updater.state = State::Disabled(Disabled::AppStore);
            return updater;
        }
        let Some(key) = option_env!("HERDR_UPDATE_PUBLIC_KEY") else {
            return updater;
        };
        if release::parse_version(APP_VERSION).is_none() || key.is_empty() {
            return updater;
        }
        if release::target_for(product).is_none() {
            updater.state = State::Disabled(Disabled::Platform);
            return updater;
        }
        #[cfg(windows)]
        if let Some(reason) = windows::missing_publisher() {
            updater.state = State::Disabled(Disabled::Unsupported(Error::from(reason).into()));
            return updater;
        }
        // At most one operation and its cancellation acknowledgement are queued.
        let (sender, receiver) = mpsc::sync_channel(2);
        let mailbox = updater.mailbox.clone();
        let cancelled = updater.cancelled.clone();
        let stopped = updater.stopped.clone();
        let authorizer = updater.authorizer.clone();
        match thread::Builder::new()
            .name("herdr-updates".into())
            .spawn(move || {
                worker(
                    product, receiver, mailbox, cancelled, stopped, authorizer, key,
                )
            }) {
            Ok(_) => {
                updater.commands = Some(sender);
                updater.state = State::Idle;
                updater.check();
            }
            Err(error) => {
                updater.state = State::Disabled(Disabled::Unsupported(Error::Start(error).into()))
            }
        }
        updater
    }

    /// Follows `[updates] channel`. A change rechecks as soon as the worker
    /// is free, so turning betas on offers a waiting one now rather than at
    /// the next hourly check, and turning them off drops a beta offer, even
    /// one already downloaded or still downloading. Neither direction ever
    /// offers a downgrade.
    pub fn set_channel(&mut self, channel: UpdateChannel) {
        if self.channel == channel {
            return;
        }
        self.channel = channel;
        if self.commands.is_some() {
            self.next_check.hurry();
        }
    }

    /// Follows `[updates] auto_update`. While on, a waiting release moves
    /// through download, install or upgrade, and restart on its own, keeping
    /// the same manifest and signature checks. Turning it off leaves any step
    /// already running alone and stops before the next one.
    pub fn set_auto_update(&mut self, auto_update: bool) {
        self.auto_update = auto_update;
    }

    /// Authorizes the Linux package install with a password the user typed
    /// in another Sheprd: the install running now takes it in place of the
    /// system authentication prompt no one may be at, or the next one does.
    /// Elsewhere nothing asks for one and it is dropped with that install.
    pub fn authorize(&self, credential: Credential) {
        self.authorizer.send(credential);
    }

    pub fn state(&self) -> &State {
        &self.state
    }

    pub fn latest_version(&self) -> Option<&str> {
        self.latest_version.as_deref()
    }

    /// A newer release is waiting for the user, either still to download or
    /// already staged. Transient checking/downloading states are not a result.
    pub fn update_available(&self) -> bool {
        matches!(
            self.state,
            State::Available { .. }
                | State::Ready { .. }
                | State::Homebrew { .. }
                | State::Restart { .. }
        )
    }

    fn send(&mut self, operation: Operation, state: State) {
        let Some(sender) = &self.commands else { return };
        if self.state.busy() || self.restart.is_some() {
            return;
        }
        let generation = self.generation.wrapping_add(1);
        self.cancelled.store(false, Ordering::Release);
        match sender.try_send(Command {
            generation,
            operation,
        }) {
            Ok(()) => {
                self.generation = generation;
                self.state = state;
                self.last = Some(operation);
                self.next_check.restart();
                if let Operation::Check(channel) = operation {
                    self.checked = channel;
                }
            }
            Err(mpsc::TrySendError::Full(_)) => (),
            Err(mpsc::TrySendError::Disconnected(_)) => {
                self.state = State::Error(Error::WorkerStopped.into());
            }
        }
    }

    /// A staged download is kept rather than rechecked, unless it came from
    /// a channel the user has since left.
    pub fn check(&mut self) {
        // Package installation has already replaced this executable. Keep its
        // restart offer instead of checking against the old in-memory version.
        if matches!(self.state, State::Restart { .. }) {
            return;
        }
        if !matches!(self.state, State::Ready { .. }) || self.checked != self.channel {
            self.send(Operation::Check(self.channel), State::Checking);
        }
    }

    pub fn download(&mut self) {
        if matches!(self.state, State::Available { .. }) {
            self.send(
                Operation::Download,
                State::Downloading {
                    received: 0,
                    total: 0,
                },
            );
        }
    }

    pub fn install(&mut self) {
        if matches!(self.state, State::Ready { .. }) {
            // Installation cannot be cancelled once a system package transaction
            // starts. The worker publishes its own progress through this state.
            self.send(
                Operation::Install,
                State::Upgrading {
                    detail: Progress::Preparing,
                },
            );
        }
    }

    pub fn upgrade(&mut self) {
        if matches!(self.state, State::Homebrew { .. }) {
            self.send(
                Operation::Upgrade,
                State::Upgrading {
                    detail: Progress::Starting,
                },
            );
        }
    }

    pub fn restart(&mut self) {
        if matches!(self.state, State::Restart { .. }) {
            self.send(Operation::Restart, State::Restarting);
        }
    }

    /// Package managers are never interrupted mid-transaction.
    fn interruptible(&self) -> bool {
        self.state.busy()
            && !matches!(
                self.state,
                State::Cancelling | State::Upgrading { .. } | State::Restarting
            )
    }

    pub fn cancel(&mut self) {
        if self.interruptible() && !self.committed {
            self.cancelled.store(true, Ordering::Release);
            let Some(sender) = &self.commands else { return };
            let generation = self.generation.wrapping_add(1);
            match sender.try_send(Command {
                generation,
                operation: Operation::Cancel,
            }) {
                Ok(()) => {
                    self.generation = generation;
                    self.restart = None;
                    self.state = State::Cancelling;
                }
                Err(_) => self.state = State::Error(Error::CancelUnacknowledged.into()),
            }
        }
    }

    /// Steps a waiting release forward when `auto_update` is on and the offer
    /// still matches the configured channel. Never retries a failed or
    /// cancelled update until the next scheduled check.
    fn advance_auto(&mut self) -> bool {
        if !self.auto_update || self.commands.is_none() || self.restart.is_some() || self.relaunched
        {
            return false;
        }
        let before = self.state.clone();
        match &self.state {
            State::Available { .. } if self.checked == self.channel => self.download(),
            State::Ready { .. } if self.checked == self.channel => self.install(),
            State::Homebrew { .. } if self.checked == self.channel => self.upgrade(),
            State::Restart { .. } => self.restart(),
            _ => {}
        }
        before != self.state
    }

    pub fn poll(&mut self) -> bool {
        self.authorizer.expire();
        // Scheduling shares the UI-side generation/cancellation path with manual checks.
        let scheduled = if self.commands.is_some() && self.next_check.due() {
            let before = self.state.clone();
            self.check();
            before != self.state
        } else {
            false
        };
        let mut changed = false;
        if let Ok(mut mailbox) = self.mailbox.try_lock()
            && let Some(message) = mailbox.take()
            && message.generation == self.generation
        {
            changed =
                self.state != message.state || message.restart.is_some() || message.relaunched;
            self.state = message.state;
            match &self.state {
                State::Available { version, .. }
                | State::Ready { version }
                | State::Homebrew { version, .. }
                | State::Restart { version } => {
                    self.latest_version = Some(version.clone());
                }
                State::Current => self.latest_version = Some(APP_VERSION.into()),
                _ => (),
            }
            if matches!(self.last, Some(Operation::Check(_))) {
                match &self.state {
                    State::Error(error) => self.next_check.failed(error),
                    State::Checking => (),
                    _ => self.next_check.succeeded(),
                }
            }
            self.restart = message.restart;
            self.relaunched |= message.relaunched;
        }
        let advanced = self.advance_auto();
        changed || scheduled || advanced
    }

    /// The new version waits only for this app to quit, which
    /// [`Self::commit_restart`] must announce as the last thing before.
    pub fn restart_ready(&self) -> bool {
        self.restart.is_some()
    }

    /// Whether the error it shows is about looking for a release, not about
    /// getting one or putting it in place.
    pub fn check_failed(&self) -> bool {
        matches!(self.state, State::Error(_)) && matches!(self.last, Some(Operation::Check(_)))
    }

    /// Opens this copy again once it has quit, for when
    /// [`Self::commit_restart`] left nobody to open the new one.
    pub fn reopen(&self) -> Result<()> {
        install::reopen(self.product)
    }

    /// Whether canceling now would stop the operation under way.
    pub fn can_cancel(&self) -> bool {
        self.interruptible() && !self.committed
    }

    /// A failed commit is also App Updates' state, so the panel shows it.
    pub fn commit_restart(&mut self) -> Result<bool, Failure> {
        if self.committed {
            return Ok(false);
        }
        // Homebrew installations restart by launching the upgraded bundle, so
        // there is no staged helper to hand over to: just quit.
        if self.relaunched {
            self.committed = true;
            return Ok(true);
        }
        let Some(guard) = &mut self.restart else {
            return Ok(false);
        };
        if self.cancelled.load(Ordering::Acquire) {
            self.restart = None;
            self.state = State::Idle;
            return Ok(false);
        }
        if let Err(error) = guard.commit() {
            let failure = Failure::from(error);
            self.state = State::Error(failure.clone());
            self.restart = None;
            return Err(failure);
        }
        self.committed = true;
        Ok(true)
    }
}

impl Drop for Updater {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Release);
        self.cancelled.store(true, Ordering::Release);
        // Disconnect, never join. Workers clean up only their own private staging.
        self.commands = None;
    }
}

fn publish(
    mailbox: &Mutex<Option<Mailbox>>,
    generation: u64,
    state: State,
    restart: Option<RestartGuard>,
) {
    publish_relaunch(mailbox, generation, state, restart, false);
}

fn publish_relaunch(
    mailbox: &Mutex<Option<Mailbox>>,
    generation: u64,
    state: State,
    restart: Option<RestartGuard>,
    relaunched: bool,
) {
    if let Ok(mut slot) = mailbox.lock() {
        *slot = Some(Mailbox {
            generation,
            state,
            restart,
            relaunched,
        });
    }
}

/// The Homebrew cask that owns this installation, re-proved on every use: the
/// user may have moved, reinstalled, or removed it since the last check.
fn cask() -> Option<brew::Cask> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let executable = std::env::current_exe().ok()?;
    let bundle = install::mac_bundle(Product::Sheprd, &executable).ok()?;
    brew::detect(&bundle, install::effective_uid().ok()?)
}

/// The tap only ever carries stable releases, so only the stable channel
/// updates a Homebrew installation through Homebrew. On the beta channel it
/// installs the signed release in place like a standalone one; Homebrew takes
/// the bundle back at its next upgrade.
fn through_homebrew<T>(channel: UpdateChannel, cask: impl FnOnce() -> Option<T>) -> bool {
    channel == UpdateChannel::Stable && cask().is_some()
}

fn version(offer: Option<&release::Offer>) -> Option<&str> {
    offer.map(|offer| offer.manifest.version.as_str())
}

/// A download staged for `previous` is kept only when a recheck offers that
/// same release again, as when a beta is promoted while it waits.
fn restage<T>(staged: Option<T>, previous: Option<&str>, found: Option<&str>) -> Option<T> {
    staged.filter(|_| found.is_some() && found == previous)
}

fn worker(
    product: Product,
    commands: Receiver<Command>,
    mailbox: Arc<Mutex<Option<Mailbox>>>,
    cancelled: Arc<AtomicBool>,
    stopped: Arc<AtomicBool>,
    authorizer: authorize::Authorizer,
    key: &'static str,
) {
    let mut offer: Option<release::Offer> = None;
    let mut prepared = None;
    let mut restart = Restart::Homebrew;
    while let Ok(command) = commands.recv() {
        if stopped.load(Ordering::Acquire) {
            break;
        }
        let generation = command.generation;
        let result: Result<State> = match command.operation {
            Operation::Check(channel) => {
                publish(&mailbox, generation, State::Checking, None);
                // Only a channel change rechecks with a download staged, and
                // that download survives only if the same release is offered.
                let staged = prepared.take();
                // Re-proved on every check, off the UI thread: the user may
                // move or replace the installation while the app runs.
                #[cfg(windows)]
                if let Some(reason) = windows::unsupported() {
                    drop(staged);
                    offer = None;
                    publish(
                        &mailbox,
                        generation,
                        State::Disabled(Disabled::Unsupported(Error::from(reason).into())),
                        None,
                    );
                    continue;
                }
                let homebrew = product == Product::Sheprd && through_homebrew(channel, cask);
                installation_format(product, &cancelled)
                    .and_then(|format| {
                        release::check(APP_VERSION, key, channel, format, &cancelled)
                    })
                    .map(|found| {
                        prepared =
                            restage(staged, version(offer.as_ref()), version(found.as_ref()));
                        offer = found;
                        match (&offer, homebrew, prepared.is_some()) {
                            (Some(offer), true, _) => State::Homebrew {
                                version: offer.manifest.version.clone(),
                                notes: offer.notes.clone(),
                            },
                            (Some(offer), false, true) => State::Ready {
                                version: offer.manifest.version.clone(),
                            },
                            (Some(offer), false, false) => State::Available {
                                version: offer.manifest.version.clone(),
                                notes: offer.notes.clone(),
                            },
                            (None, ..) => State::Current,
                        }
                    })
            }
            Operation::Download => match &offer {
                Some(offer) => prepare(product, offer, &cancelled, |received, total| {
                    publish(
                        &mailbox,
                        generation,
                        State::Downloading { received, total },
                        None,
                    );
                })
                .map(|candidate| {
                    prepared = Some(candidate);
                    State::Ready {
                        version: offer.manifest.version.clone(),
                    }
                }),
                None => Err(Error::MissingOffer),
            },
            Operation::Install => match prepared.take() {
                Some(Prepared::Standalone(candidate)) => {
                    publish(&mailbox, generation, State::Installing, None);
                    match install::install_and_restart(candidate, &cancelled) {
                        Ok(guard) => {
                            publish(
                                &mailbox,
                                generation,
                                State::Installing,
                                Some(RestartGuard::Standalone(guard)),
                            );
                            // Keep receiving commands: cancellation/commit failure may leave
                            // this app alive even after the helper becomes ready.
                            continue;
                        }
                        Err(error) => Err(error),
                    }
                }
                #[cfg(target_os = "linux")]
                Some(Prepared::Package(candidate)) => {
                    let installed = linux::install(candidate, &cancelled, &authorizer, |detail| {
                        publish(&mailbox, generation, State::Upgrading { detail }, None);
                    });
                    authorizer.clear();
                    installed.and_then(|executable| {
                        restart = Restart::Package(executable);
                        Ok(State::Restart {
                            version: version(offer.as_ref()).ok_or(Error::MissingOffer)?.into(),
                        })
                    })
                }
                None => Err(Error::MissingPrepared),
            },
            Operation::Upgrade => match (&offer, cask()) {
                (Some(offer), Some(cask)) => brew::upgrade(
                    &cask,
                    APP_VERSION,
                    &offer.manifest.version,
                    &cancelled,
                    |detail| {
                        publish(&mailbox, generation, State::Upgrading { detail }, None);
                    },
                )
                .map(|version| {
                    restart = Restart::Homebrew;
                    State::Restart { version }
                }),
                (None, _) => Err(Error::MissingOffer),
                (_, None) => Err(Error::MissingCask),
            },
            Operation::Restart => match restart.launch() {
                Ok(Some(guard)) => {
                    publish(&mailbox, generation, State::Restarting, Some(guard));
                    continue;
                }
                Ok(None) => {
                    // The upgraded app is starting, so this one must quit. The
                    // mailbox keeps only the latest message: publishing the
                    // relaunch last is what keeps it from being overwritten.
                    publish_relaunch(&mailbox, generation, State::Restarting, None, true);
                    continue;
                }
                Err(error) => Err(error),
            },
            Operation::Cancel => {
                prepared = None;
                authorizer.clear();
                Ok(State::Idle)
            }
        };
        if stopped.load(Ordering::Acquire) {
            break;
        }
        // A password waits only for an install still on its way: none after
        // a failure, or when there is nothing to install.
        if !matches!(
            result,
            Ok(State::Available { .. } | State::Ready { .. } | State::Restart { .. })
        ) {
            authorizer.clear();
        }
        let state = if cancelled.load(Ordering::Acquire) {
            prepared = None;
            authorizer.clear();
            State::Idle
        } else {
            // Display text never carries remote diagnostics, so it is safe to log.
            result.unwrap_or_else(|error| {
                if matches!(error, Error::PacmanManaged) {
                    return State::Disabled(Disabled::Unsupported(error.into()));
                }
                tracing::warn!(category = "updater", %error, "update operation failed");
                State::Error(error.into())
            })
        };
        publish(&mailbox, generation, state, None);
    }
}

pub fn run_helper(args: &[OsString]) -> Option<ExitCode> {
    run_helper_for(Product::Sheprd, args)
}

/// [`run_helper`] in the app `product` names, whose bundle it replaces.
pub fn run_helper_for(product: Product, args: &[OsString]) -> Option<ExitCode> {
    // The App Store replaces this bundle itself; no argument may make this
    // copy swap it.
    if cfg!(feature = "mas") {
        return None;
    }
    #[cfg(target_os = "linux")]
    if product == Product::Sheprd
        && let Some(code) = linux::run_helper(args)
    {
        return Some(code);
    }
    install::run_helper(product, args)
}

#[cfg(test)]
mod tests;
