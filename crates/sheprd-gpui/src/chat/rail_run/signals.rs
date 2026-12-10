//! Ends a command along with this process. The command runs in a process
//! group of its own, so a time limit or Ctrl+C that reaches this process is
//! passed to the command and every worker it started, and the panel says it
//! was stopped rather than showing it running for good.

use nix::{
    sys::signal::{SigSet, Signal, killpg},
    unistd::Pid,
};
use rustix::process::{WaitId, WaitIdOptions, waitid};
use std::{
    io::{self, Write as _},
    os::unix::process::CommandExt as _,
    process::{Child, Command, ExitStatus, Stdio},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    thread,
};

/// Waits for this process to close the pipe it reads. A line first says the
/// command ended by itself; without one this process is gone, killed perhaps,
/// and the group this shell is in goes with it. It starts with the group's
/// signals held back, so one that stops the command leaves it be.
const GUARD: &str = "read -r _ && exit; kill -KILL 0";

/// Makes `command` lead a process group of its own.
pub(super) fn lead_group(command: &mut Command) {
    command.process_group(0);
}

struct State {
    /// The command's group, until the command is reaped and its id may
    /// become another's.
    group: Option<Pid>,
    stopped: bool,
}

/// A running command's process group.
pub(super) struct Group {
    state: Arc<Mutex<State>>,
    guard: Option<Child>,
}

impl Group {
    /// The group `child` leads, ended if this process is. Holds this thread's
    /// signals back, and those of every thread it starts from now on, for a
    /// thread that passes them to the group.
    pub(super) fn of(child: &Child) -> Self {
        let mut signals = SigSet::empty();
        signals.add(Signal::SIGHUP);
        signals.add(Signal::SIGINT);
        signals.add(Signal::SIGTERM);
        let held = signals.thread_block();
        let group = i32::try_from(child.id()).ok();
        let guard = group.and_then(|group| {
            sheprd_client::new_command("/bin/sh")
                .args(["-c", GUARD])
                .process_group(group)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                // The command may have ended already.
                .inspect_err(|error| tracing::debug!(%error, "command runs without a guard"))
                .ok()
        });
        let state = Arc::new(Mutex::new(State {
            group: group.map(Pid::from_raw),
            stopped: false,
        }));
        match held {
            Ok(()) => {
                let state = state.clone();
                thread::spawn(move || {
                    while let Ok(signal) = signals.wait() {
                        forward(&state, signal);
                    }
                });
            }
            Err(error) => tracing::debug!(%error, "signals not passed on to the command"),
        }
        Self { state, guard }
    }

    #[cfg(test)]
    pub(super) fn forward(&self, signal: Signal) {
        forward(&self.state, signal);
    }

    /// Waits for `child`, which leads this group, and gives its id up in the
    /// same step: no signal goes to whoever the id names next.
    pub(super) fn wait(&self, child: &mut Child) -> io::Result<ExitStatus> {
        let pid = rustix::process::Pid::from_child(child);
        loop {
            // Leaves it a zombie, which keeps its id.
            match waitid(
                WaitId::Pid(pid),
                WaitIdOptions::EXITED | WaitIdOptions::NOWAIT,
            ) {
                Ok(_) => break,
                Err(rustix::io::Errno::INTR) => {}
                Err(error) => return Err(error.into()),
            }
        }
        let mut state = lock(&self.state);
        state.group = None;
        child.wait()
    }

    /// Lets go of what the command left running, as a shell does, unless a
    /// signal stopped it: then that ends too. Whether one did.
    pub(super) fn end(mut self) -> bool {
        let stopped = lock(&self.state).stopped;
        if let Some(mut guard) = self.guard.take() {
            if let Some(mut pipe) = guard.stdin.take()
                && !stopped
            {
                // A guard that is gone has nothing left to be told.
                let _ = pipe.write_all(b"\n");
            }
            let _ = guard.wait();
        }
        stopped
    }
}

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Passes `signal` to the whole group, while its command runs.
fn forward(state: &Mutex<State>, signal: Signal) {
    let mut state = lock(state);
    let Some(group) = state.group else { return };
    state.stopped = true;
    if let Err(error) = killpg(group, signal) {
        tracing::debug!(%error, "signal not passed on to the command");
    }
}

/// Whether `signal` is one that asks a command to end, as against a crash.
pub(super) fn ends(signal: i32) -> bool {
    matches!(
        Signal::try_from(signal),
        Ok(Signal::SIGHUP | Signal::SIGINT | Signal::SIGKILL | Signal::SIGTERM)
    )
}
