//! Keeping the app running (`keep_running`): started when nobody quit it and
//! it is not there, whether it crashed, was killed, or never opened at login,
//! as on desktops that ignore autostart entries.
//!
//! It must be found stopped twice in a row, with a desktop to open in, so a
//! login that opens the app itself, or an app restarting, is left to do so.
//! An app that keeps ending soon after it started is tried less and less
//! often.

use crate::paths::Paths;
use sheprd_client::{ScriptHost, app_host, app_host::AppState};
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::AtomicBool,
        mpsc::{Receiver, TryRecvError, channel},
    },
    time::{Duration, Instant},
};

/// Between two looks at an app that is not running.
const CHECK: Duration = Duration::from_secs(10);
/// An app that ran this long did not fail to start.
const SETTLED: Duration = Duration::from_secs(5 * 60);
/// The first wait after a start that did not last; it doubles up to
/// [`MAX_BACKOFF`].
const BACKOFF: Duration = Duration::from_secs(30);
const MAX_BACKOFF: Duration = Duration::from_secs(30 * 60);

/// What to do about the app now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Wait,
    /// Look whether it could start.
    Look,
    Start,
}

/// When to look for the app and when to start it, without doing either.
#[derive(Debug, Default)]
struct Plan {
    /// Not before this.
    next: Option<Instant>,
    /// The last look found it stopped, with a desktop to open in.
    stopped: bool,
    running_since: Option<Instant>,
    /// Starts since the app last ran for [`SETTLED`].
    starts: u32,
}

impl Plan {
    /// The app needs nothing: it runs, or it is not wanted.
    fn rest(&mut self, running: bool, now: Instant) {
        self.stopped = false;
        self.next = None;
        if running {
            let since = *self.running_since.get_or_insert(now);
            if now.saturating_duration_since(since) >= SETTLED {
                self.starts = 0;
            }
        } else {
            self.running_since = None;
            self.starts = 0;
        }
    }

    /// The app is wanted and does not run.
    fn step(&mut self, now: Instant) -> Step {
        if self.running_since.take().is_some() {
            self.next = Some(now + self.backoff());
        }
        if self.next.is_some_and(|next| now < next) {
            return Step::Wait;
        }
        if !self.stopped {
            return Step::Look;
        }
        self.stopped = false;
        self.starts = self.starts.saturating_add(1);
        Step::Start
    }

    fn looked(&mut self, stopped: bool, now: Instant) {
        self.stopped = stopped;
        self.next = Some(now + CHECK);
    }

    /// A start ended; whether the app now runs shows by its lock.
    fn started(&mut self, now: Instant) {
        self.next = Some(now + self.backoff().max(CHECK));
    }

    fn backoff(&self) -> Duration {
        match self.starts {
            0 => Duration::ZERO,
            starts => BACKOFF
                .saturating_mul(1 << (starts - 1).min(10))
                .min(MAX_BACKOFF),
        }
    }
}

/// Looks and starts on a thread of its own, so notifications never wait.
pub(super) struct Keeper {
    app: PathBuf,
    lock: PathBuf,
    quit: PathBuf,
    plan: Plan,
    /// The running look or start, and which of them it is.
    work: Option<(Step, Receiver<sheprd_client::Result<AppState>>)>,
}

impl Keeper {
    pub(super) fn new(paths: &Paths, app: &Path) -> Self {
        Self {
            app: app.to_owned(),
            lock: paths.running_lock(),
            quit: paths.quit_mark(),
            plan: Plan::default(),
            work: None,
        }
    }

    pub(super) fn tick(&mut self, wanted: bool, now: Instant) {
        if let Some((step, done)) = &self.work {
            let result = match done.try_recv() {
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => None,
                Ok(result) => Some(result),
            };
            match (step, result) {
                (Step::Start, result) => {
                    match result {
                        Some(Ok(AppState::Running)) => tracing::info!("Started Sheprd"),
                        Some(Err(error)) => tracing::warn!(%error, "Cannot start Sheprd"),
                        other => tracing::warn!(?other, "Sheprd was not started"),
                    }
                    self.plan.started(now);
                }
                (_, result) => {
                    if let Some(Err(error)) = &result {
                        tracing::warn!(%error, "Cannot tell whether Sheprd can start");
                    }
                    let stopped = matches!(result, Some(Ok(AppState::Stopped)));
                    self.plan.looked(stopped, now);
                }
            }
            self.work = None;
        }
        if !wanted {
            self.plan.rest(false, now);
            return;
        }
        if sheprd_notify::presence::app_posting(&self.lock) {
            self.plan.rest(true, now);
            return;
        }
        if sheprd_notify::keep::was_quit(&self.quit) {
            self.plan.rest(false, now);
            return;
        }
        let step = self.plan.step(now);
        if step == Step::Wait {
            return;
        }
        if step == Step::Start {
            tracing::info!("Sheprd is not running; starting it");
        }
        let app = self.app.clone();
        let (send, done) = channel();
        let spawned = std::thread::Builder::new()
            .name("keep-running".into())
            .spawn(move || {
                let run = if step == Step::Start {
                    app_host::start
                } else {
                    app_host::state
                };
                let _ = send.send(run(ScriptHost::Local, Some(&app), &AtomicBool::new(false)));
            });
        match spawned {
            Ok(_) => self.work = Some((step, done)),
            Err(error) => {
                tracing::warn!(%error, "Cannot look after Sheprd");
                self.plan.looked(false, now);
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
