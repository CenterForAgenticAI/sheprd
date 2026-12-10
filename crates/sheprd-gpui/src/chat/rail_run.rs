//! `sheprd chat rail run -- COMMAND`: runs a command and shows how it goes in
//! a panel of the chat's right sidebar, as an agent cannot while it waits for
//! its own tests. The command's output and exit status pass through, so a
//! caller may put this in front of any test command. A panel that cannot be
//! shown never stops the command or changes how it ends.

mod board;
mod output;
mod panel;
#[cfg(feature = "integration-test")]
pub(super) mod preview;
mod progress;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod signals;
#[cfg(test)]
mod tests;

use crate::cli::control::ChatRailRun;
use board::Board;
use panel::{Check, State};
use progress::Progress;
use std::{
    ffi::{OsStr, OsString},
    io::{self, Write},
    process::{Child, ExitStatus, Stdio},
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, mpsc},
    thread,
    time::{Duration, Instant},
};

/// How often the panel follows a command that is busy finishing tests.
const PERIOD: Duration = Duration::from_secs(1);
/// How long output may keep coming once the command ended: something it left
/// in the background can hold its pipes open for good.
const GRACE: Duration = Duration::from_secs(2);
/// What a shell exits with for a command it cannot start.
const CANNOT_START: u8 = 127;

/// How a command went.
pub(crate) struct Report {
    /// What to exit with: the command's own status, or 128 and the signal
    /// that ended it, as a shell gives it.
    pub(crate) status: u8,
    /// Why the command could not start.
    pub(crate) error: Option<io::Error>,
    /// Why the panel does not show it.
    pub(crate) hidden: Option<super::pull_requests::Error>,
    check: Check,
}

impl Report {
    /// The report for `--json`.
    pub(crate) fn json(&self) -> serde_json::Value {
        let progress = &self.check.progress;
        serde_json::json!({
            "name": self.check.name,
            "result": match self.check.state {
                State::Running => "running",
                State::Passed => "passed",
                State::Failed => "failed",
                State::Stopped => "stopped",
            },
            "status": self.status,
            "passed": progress.passed,
            "failed": progress.failed,
            "skipped": progress.skipped,
            "failures": progress.failures,
            "elapsed_ms": u64::try_from(self.check.elapsed.as_millis()).unwrap_or(u64::MAX),
            "shown": self.hidden.is_none(),
        })
    }
}

/// The check, between the threads that read its output and the one that
/// shows it.
struct Shared {
    state: Mutex<Live>,
    changed: Condvar,
}

struct Live {
    check: Check,
    /// The panel does not show the check as it is.
    stale: bool,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Live> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn read(&self, line: &str) {
        let mut live = self.lock();
        let before = (live.check.progress.done(), live.check.progress.share());
        live.check.progress.read(line);
        if before != (live.check.progress.done(), live.check.progress.share()) {
            live.stale = true;
            self.changed.notify_all();
        }
    }
}

/// Runs `run`'s command in this process's folder and environment. `env` is
/// [`sheprd_chat_protocol::AGENT_CHAT_ENV`]'s value; with `quiet`, the
/// command's standard output goes to standard error instead.
pub(crate) fn run(run: &ChatRailRun, env: Option<&OsStr>, quiet: bool) -> Report {
    let board = if run.worktree {
        Board::worktree()
    } else {
        Board::chat(env)
    };
    let out: Box<dyn Write + Send> = if quiet {
        Box::new(io::stderr())
    } else {
        Box::new(io::stdout())
    };
    run_on(run, board, out, Box::new(io::stderr()))
}

fn run_on(
    run: &ChatRailRun,
    board: super::pull_requests::Result<Board>,
    out: Box<dyn Write + Send>,
    err: Box<dyn Write + Send>,
) -> Report {
    let started = Instant::now();
    let shared = Arc::new(Shared {
        state: Mutex::new(Live {
            check: Check {
                name: check_name(run),
                state: State::Running,
                progress: Progress::default(),
                elapsed: Duration::ZERO,
            },
            stale: true,
        }),
        changed: Condvar::new(),
    });
    // Before any other thread starts, and before this process holds its
    // signals back, which the command would inherit.
    let child = spawn(&run.command);
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    let group = child.as_ref().ok().map(signals::Group::of);
    let shown = board.map(|board| {
        let (shared, id, title) = (shared.clone(), run.id.clone(), run.title.clone());
        thread::spawn(move || publish(&board, &id, &title, &shared))
    });

    let ended = child.and_then(|child| {
        follow(child, &shared, out, err, |child| {
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            if let Some(group) = &group {
                return group.wait(child);
            }
            child.wait()
        })
    });
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    let stopped = group.is_some_and(signals::Group::end);
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    let stopped = false;
    let (status, state, error) = match ended {
        Ok(status) => {
            let (status, killed) = code(status);
            let state = match status {
                _ if stopped || killed => State::Stopped,
                0 => State::Passed,
                _ => State::Failed,
            };
            (status, state, None)
        }
        Err(error) => (CANNOT_START, State::Failed, Some(error)),
    };
    let check = {
        let mut live = shared.lock();
        live.check.state = state;
        live.check.elapsed = started.elapsed();
        live.stale = true;
        live.check.clone()
    };
    shared.changed.notify_all();
    let hidden = match shown.map(thread::JoinHandle::join) {
        Ok(Ok(shown)) => shown.err(),
        Ok(Err(_)) => Some(super::pull_requests::Error::Closed),
        Err(error) => Some(error),
    };
    Report {
        status,
        error,
        hidden,
        check,
    }
}

/// The name a run goes by: `--name`, else its command.
fn check_name(run: &ChatRailRun) -> String {
    match &run.name {
        Some(name) => panel::name(name),
        None => {
            let words: Vec<_> = run
                .command
                .iter()
                .map(|arg| arg.to_string_lossy())
                .collect();
            panel::name(&words.join(" "))
        }
    }
}

fn spawn(command: &[OsString]) -> io::Result<Child> {
    let (program, args) = command
        .split_first()
        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
    let mut command = sheprd_client::new_command(program);
    command
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        signals::lead_group(&mut command);
        // A terminal stops a group in its background that reads from it.
        if io::IsTerminal::is_terminal(&io::stdin()) {
            command.stdin(Stdio::null());
        }
    }
    command.spawn()
}

/// Passes the command's output on until it ends, which `wait` waits for; how
/// it ended.
fn follow(
    mut child: Child,
    shared: &Arc<Shared>,
    out: Box<dyn Write + Send>,
    err: Box<dyn Write + Send>,
    wait: impl FnOnce(&mut Child) -> io::Result<ExitStatus>,
) -> io::Result<ExitStatus> {
    let (ended, readers) = mpsc::channel::<()>();
    let read = |pipe: Option<Box<dyn io::Read + Send>>, to: Box<dyn Write + Send>| {
        if let Some(pipe) = pipe {
            let (shared, ended) = (shared.clone(), ended.clone());
            thread::spawn(move || {
                output::pass(pipe, to, |line| shared.read(line));
                drop(ended);
            });
        }
    };
    read(child.stdout.take().map(|pipe| Box::new(pipe) as _), out);
    read(child.stderr.take().map(|pipe| Box::new(pipe) as _), err);
    drop(ended);
    let status = wait(&mut child)?;
    // Nothing is ever sent: this returns once both readers are done.
    let _ = readers.recv_timeout(GRACE);
    Ok(status)
}

/// What to exit with for `status`, and whether someone ended the command,
/// as against it crashing.
fn code(status: ExitStatus) -> (u8, bool) {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    if let Some(signal) = std::os::unix::process::ExitStatusExt::signal(&status) {
        let shell = 128 | u8::try_from(signal).unwrap_or(0);
        return (shell, signals::ends(signal));
    }
    // Windows statuses go past a byte; a failure must not become 0.
    let code = status.code().unwrap_or(1);
    let byte = u8::try_from(code).unwrap_or(1);
    (byte, false)
}

/// Shows the check at once, then as it changes, at most every [`PERIOD`],
/// until it ends; whether it shows how the check ended.
fn publish(
    board: &Board,
    id: &str,
    title: &str,
    shared: &Shared,
) -> super::pull_requests::Result<()> {
    let mut reachable = true;
    loop {
        let check = {
            let live = shared.lock();
            let mut live = shared
                .changed
                .wait_while(live, |live| {
                    // A chat that could not take the panel gets one more
                    // try, with how the check ended.
                    !live.stale || (!reachable && live.check.state == State::Running)
                })
                .unwrap_or_else(PoisonError::into_inner);
            live.stale = false;
            live.check.clone()
        };
        let shown = board.update(id, |panel| panel::with_check(panel, id, title, &check));
        if check.state != State::Running {
            return shown;
        }
        reachable = shown.is_ok();
        let live = shared.lock();
        drop(
            shared
                .changed
                .wait_timeout_while(live, PERIOD, |live| live.check.state == State::Running),
        );
    }
}
