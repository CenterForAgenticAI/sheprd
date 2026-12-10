//! Passes the signals that would end this process on to its command, so a
//! time limit or Ctrl+C ends the command and the panel says it was stopped
//! rather than showing it running for good.

use nix::{
    sys::signal::{SigSet, Signal, kill},
    unistd::Pid,
};
use std::{
    io::{IsTerminal as _, stderr},
    process::Child,
    sync::{Arc, Mutex, PoisonError},
    thread,
};

#[derive(Default)]
struct State {
    /// The command, until it was waited for and its id may be another's.
    child: Option<Pid>,
    stopped: bool,
}

pub(super) struct Forwarded(Arc<Mutex<State>>);

impl Forwarded {
    /// Holds this thread's signals back, and those of every thread it starts
    /// from now on, for a thread that passes them to `child`.
    pub(super) fn to(child: &Child) -> Self {
        let state = Arc::new(Mutex::new(State {
            child: i32::try_from(child.id()).ok().map(Pid::from_raw),
            stopped: false,
        }));
        let mut signals = SigSet::empty();
        signals.add(Signal::SIGHUP);
        signals.add(Signal::SIGINT);
        signals.add(Signal::SIGTERM);
        if let Err(error) = signals.thread_block() {
            tracing::debug!(%error, "signals not passed on to the command");
            return Self(state);
        }
        let shared = state.clone();
        thread::spawn(move || {
            while let Ok(signal) = signals.wait() {
                let mut state = shared.lock().unwrap_or_else(PoisonError::into_inner);
                state.stopped = true;
                // A terminal's Ctrl+C reached the command already, and a
                // second one makes some runners skip their cleanup.
                if (signal != Signal::SIGINT || !stderr().is_terminal())
                    && let Some(child) = state.child
                    && let Err(error) = kill(child, signal)
                {
                    tracing::debug!(%error, "signal not passed on to the command");
                }
            }
        });
        Self(state)
    }

    /// Stops passing signals on, as the command ended; whether one came.
    pub(super) fn end(self) -> bool {
        let mut state = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        state.child = None;
        state.stopped
    }
}

/// Whether `signal` is one that asks a command to end, as against a crash.
pub(super) fn ends(signal: i32) -> bool {
    matches!(
        Signal::try_from(signal),
        Ok(Signal::SIGHUP | Signal::SIGINT | Signal::SIGKILL | Signal::SIGTERM)
    )
}
