//! One-shot POSIX shell scripts on this machine, an SSH host, or a WSL
//! distribution.
//!
//! This exists for work the endpoint connection cannot express, such as Git
//! plumbing in a remote checkout or `herdr` CLI queries whose methods are not
//! advertised to GUI clients. It never touches a daemon connection.
use crate::{Error, Result, SshLane, SshOrigin, catalog::validate_target, wsl};
use std::{
    io::{Read, Write},
    process::Command,
    sync::atomic::AtomicBool,
    time::Duration,
};

/// Where a script runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScriptHost<'a> {
    Local,
    /// A validated `[user@]host` target, using the endpoint SSH trust policy,
    /// and which of the host's shared connections the script runs on: the
    /// bulk lane for scripts that move real data, so they never delay small
    /// reads.
    Ssh(&'a str, SshLane),
    /// A WSL distribution, reached through `wsl.exe` on a Windows client.
    Wsl(&'a str),
}

/// Bounds for one script run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScriptLimits {
    /// Maximum stdout bytes accepted before the script is killed.
    pub output: u64,
    /// Longest interval without stdin/stdout/stderr progress.
    pub idle: Duration,
}

/// Quote `value` as one POSIX shell word.
pub fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

/// The line that runs `words`, the program first, through `sh`, each as its
/// own single-quoted word, for typing into an interactive shell; `None`
/// when one holds a quote or a control character.
pub fn quoted_line(words: &[&str]) -> Option<String> {
    if words
        .iter()
        .any(|word| word.contains('\'') || word.chars().any(char::is_control))
    {
        return None;
    }
    let quoted: Vec<String> = words.iter().map(|word| format!("'{word}'")).collect();
    Some(format!(" sh -c 'exec \"$0\" \"$@\"' {}", quoted.join(" ")))
}

/// Run `script` with `/bin/sh`, streaming `input` to its stdin and its stdout
/// to `output`. Returns the number of stdout bytes written.
///
/// Blocking: call only on a background worker. Cancellation and limit
/// failures kill the child (an SSH child takes its remote session with it).
/// A failing exit retains a bounded, control-free stderr tail as a diagnostic.
/// Linux and macOS clients run every host; a Windows client runs only WSL
/// distributions.
#[track_caller]
pub fn run_script(
    host: ScriptHost<'_>,
    script: &str,
    input: impl Read + Send,
    output: impl Write + Send,
    limits: ScriptLimits,
    cancelled: &AtomicBool,
) -> Result<u64> {
    run_script_from(
        SshOrigin::here(),
        host,
        script,
        input,
        output,
        limits,
        cancelled,
    )
}

/// [`run_script`] counted for `origin` on an SSH host, for code that runs the
/// scripts of other features.
pub fn run_script_from(
    origin: SshOrigin,
    host: ScriptHost<'_>,
    script: &str,
    input: impl Read + Send,
    output: impl Write + Send,
    limits: ScriptLimits,
    cancelled: &AtomicBool,
) -> Result<u64> {
    match host {
        ScriptHost::Local => {}
        ScriptHost::Ssh(target, _) => validate_target(target)?,
        ScriptHost::Wsl(distro) => {
            if !wsl::valid_distro(distro) {
                return Err(wsl::Error::InvalidDistro.into());
            }
        }
    }
    let sh = || format!("/bin/sh -c {}", shell_quote(script));
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    match host {
        ScriptHost::Local => {
            let mut command = crate::new_command("/bin/sh");
            command.args(["-c", script]);
            run_script_command(command, input, output, limits, cancelled)
        }
        ScriptHost::Ssh(target, lane) => run_remote(
            origin,
            (target, lane),
            &sh(),
            input,
            output,
            limits,
            cancelled,
        ),
        ScriptHost::Wsl(_) => Err(wsl::Error::Unsupported.into()),
    }
    // This machine has no `/bin/sh`; a remote host runs the script.
    #[cfg(windows)]
    match host {
        ScriptHost::Local => Err(Error::ScriptUnsupported),
        ScriptHost::Ssh(target, lane) => run_remote(
            origin,
            (target, lane),
            &sh(),
            input,
            output,
            limits,
            cancelled,
        ),
        ScriptHost::Wsl(distro) => run_script_command(
            wsl::command(distro, script),
            input,
            output,
            limits,
            cancelled,
        ),
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        let _ = (origin, sh, input, output, limits, cancelled);
        Err(Error::ScriptUnsupported)
    }
}

/// [`run_script`] with PowerShell, for an SSH host that turned out to be
/// Windows: see [`crate::ssh::powershell::rejected_posix`].
#[track_caller]
pub(crate) fn run_powershell(
    target: &str,
    lane: SshLane,
    script: &str,
    input: impl Read + Send,
    output: impl Write + Send,
    limits: ScriptLimits,
    cancelled: &AtomicBool,
) -> Result<u64> {
    validate_target(target)?;
    run_remote(
        SshOrigin::here(),
        (target, lane),
        &crate::ssh::powershell::encoded_command(script),
        input,
        output,
        limits,
        cancelled,
    )
}

/// Runs `remote`, a command line for the host's login shell, on a validated
/// target's shared connection.
fn run_remote(
    origin: SshOrigin,
    (target, lane): (&str, SshLane),
    remote: &str,
    input: impl Read + Send,
    output: impl Write + Send,
    limits: ScriptLimits,
    cancelled: &AtomicBool,
) -> Result<u64> {
    // Held until the script's child is reaped, as its shared channel.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    let (command, _channel) = crate::ssh::mux::command(
        origin,
        target,
        remote,
        lane,
        std::time::Instant::now() + limits.idle,
        || cancelled.load(std::sync::atomic::Ordering::Acquire),
    )
    .map_err(|error| match error {
        Error::Ssh(crate::ssh::Error::Cancelled) => Error::ScriptCancelled,
        Error::Ssh(crate::ssh::Error::Timeout) => Error::ScriptTimeout,
        other => other,
    })?;
    // Windows OpenSSH cannot share a connection.
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    let command = {
        let _ = lane;
        crate::ssh::command(origin, target, remote)
    };
    run_script_command(command, input, output, limits, cancelled)
}

/// Execute a caller-prepared script command with the same streaming bounds,
/// cancellation, and child cleanup as [`run_script`]. The caller owns remote
/// authentication and shell quoting, and must keep any temporary credentials
/// alive until this blocking call returns. Call only on a background worker.
pub fn run_script_command(
    command: Command,
    input: impl Read + Send,
    output: impl Write + Send,
    limits: ScriptLimits,
    cancelled: &AtomicBool,
) -> Result<u64> {
    if cancelled.load(std::sync::atomic::Ordering::Acquire) {
        return Err(Error::ScriptCancelled);
    }
    #[cfg(any(target_os = "linux", target_os = "macos", windows))]
    {
        runner::run(command, input, output, limits, cancelled)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        let _ = (command, input, output, limits);
        Err(Error::ScriptUnsupported)
    }
}

#[cfg(test)]
#[path = "script_tests/wsl.rs"]
mod wsl_tests;

#[cfg(all(test, any(unix, windows)))]
#[path = "script_tests/descendants.rs"]
mod descendants_tests;

#[cfg(all(test, any(unix, windows)))]
#[path = "script_tests/late_input.rs"]
mod late_input_tests;

#[cfg(test)]
#[path = "script_tests/ssh_output.rs"]
mod ssh_output_tests;

#[cfg(all(test, windows))]
#[path = "script_tests/overlapped_handles.rs"]
mod overlapped_handles_tests;

/// Streams a script child's pipes under the output and idle bounds. On Unix
/// the child leads its own process group, so stopping it reaches its
/// descendants too. On Windows the child is `wsl.exe` or `ssh`, and killing it
/// ends the shell it started in the distribution or the remote session; a
/// background process that shell left behind loses only its pipes.
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
mod runner {
    use super::*;
    #[cfg(unix)]
    use crate::ssh::ChildGuard;
    #[cfg(windows)]
    use process_wrap::std::{CommandWrap, CreationFlags, JobObject};
    #[cfg(unix)]
    use std::os::unix::process::CommandExt;
    use std::{
        io::{self, ErrorKind},
        process::{Command, Stdio},
        sync::{
            Condvar, Mutex, PoisonError,
            atomic::{AtomicU64, Ordering},
        },
        thread,
        time::Instant,
    };

    const CHUNK: usize = 65536;
    const POLL: Duration = Duration::from_millis(10);
    /// Bytes of stderr retained for diagnostics; older output is discarded.
    const STDERR_TAIL: usize = 4096;

    // The job owns descendants even if the original command already exited.
    // A safe wrapper assigns the suspended child before it can fork.
    //
    // process-wrap's `JobObjectChild::try_wait` takes one message off the
    // job's completion port per call, and its `wait` (and `kill`, which
    // waits) then blocks without a bound for one more. A job of one process
    // posts three: polling every few milliseconds while a pipe worker
    // finishes can take the last, and the wait after the loop never returns.
    // So the guard polls and reaps the process itself, and ends the job with
    // `start_kill` alone.
    #[cfg(windows)]
    struct ChildGuard(Box<dyn process_wrap::std::ChildWrapper>);

    #[cfg(windows)]
    impl ChildGuard {
        fn try_wait(&mut self) -> io::Result<Option<std::process::ExitStatus>> {
            self.0.inner_mut().try_wait()
        }

        /// Ends every process in the job, then reaps the child. A child that
        /// already exited keeps its own status.
        fn stop(&mut self) -> io::Result<std::process::ExitStatus> {
            let _ = self.0.start_kill();
            self.0.inner_mut().wait()
        }
    }

    #[cfg(windows)]
    impl Drop for ChildGuard {
        fn drop(&mut self) {
            let _ = self.stop();
        }
    }

    fn diagnostic(tail: &[u8]) -> String {
        String::from_utf8_lossy(tail)
            .chars()
            .map(|c| if c.is_control() && c != '\n' { ' ' } else { c })
            .collect::<String>()
            .trim()
            .to_owned()
    }

    /// Milliseconds since `start` of the latest I/O on any stream.
    struct Progress {
        start: Instant,
        last: AtomicU64,
    }

    impl Progress {
        fn touch(&self) {
            let now = u64::try_from(self.start.elapsed().as_millis()).unwrap_or(u64::MAX);
            self.last.store(now, Ordering::Release);
        }

        fn idle(&self) -> Duration {
            let last = Duration::from_millis(self.last.load(Ordering::Acquire));
            self.start.elapsed().saturating_sub(last)
        }
    }

    fn feed(mut input: impl Read, mut stdin: impl Write, progress: &Progress) -> Result<()> {
        let mut buffer = [0u8; CHUNK];
        loop {
            let n = match input.read(&mut buffer) {
                Ok(0) => return Ok(()),
                Ok(n) => n,
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) => return Err(Error::ScriptInput(e)),
            };
            match stdin.write_all(&buffer[..n]) {
                Ok(()) => progress.touch(),
                // The script may legitimately exit without reading its input;
                // its exit status decides the outcome.
                Err(e) if e.kind() == ErrorKind::BrokenPipe => return Ok(()),
                Err(e) => return Err(Error::ScriptIo(e)),
            }
        }
    }

    fn drain(
        mut stdout: impl Read,
        mut output: impl Write,
        limit: u64,
        progress: &Progress,
    ) -> Result<u64> {
        let mut buffer = [0u8; CHUNK];
        let mut total = 0u64;
        loop {
            let n = match stdout.read(&mut buffer) {
                Ok(0) => break,
                Ok(n) => n,
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) => return Err(Error::ScriptIo(e)),
            };
            progress.touch();
            total = total.saturating_add(n as u64);
            if total > limit {
                return Err(Error::ScriptOutputLimit);
            }
            output
                .write_all(&buffer[..n])
                .map_err(Error::ScriptOutput)?;
        }
        output.flush().map_err(Error::ScriptOutput)?;
        Ok(total)
    }

    fn tail(mut stderr: impl Read, progress: &Progress) -> io::Result<Vec<u8>> {
        let mut kept = Vec::new();
        let mut buffer = [0u8; 1024];
        loop {
            let n = match stderr.read(&mut buffer) {
                Ok(0) => return Ok(kept),
                Ok(n) => n,
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            };
            progress.touch();
            kept.extend_from_slice(&buffer[..n]);
            if kept.len() > STDERR_TAIL {
                kept.drain(..kept.len() - STDERR_TAIL);
            }
        }
    }

    pub(super) fn run(
        mut command: Command,
        input: impl Read + Send,
        output: impl Write + Send,
        limits: ScriptLimits,
        cancelled: &AtomicBool,
    ) -> Result<u64> {
        // A fresh process group holds only this script and its descendants, so
        // stopping it can reach children that would otherwise keep the output
        // pipes open, and a terminal's signals never reach it.
        #[cfg(unix)]
        command.process_group(0);
        command.stdin(Stdio::piped());
        #[cfg(unix)]
        command.stdout(Stdio::piped()).stderr(Stdio::piped());
        // OpenSSH for Windows' `ssh.exe` stops delivering output into a
        // synchronous pipe once its stdin has ended, as it does here after the
        // input, on stderr as on stdout; see `overlapped_output`. The command,
        // dropped when spawned, takes the child's ends with it, so an exited
        // child reads as closed.
        #[cfg(windows)]
        let (stdout, stderr) = {
            let (stdout, out) = crate::overlapped_output().map_err(Error::ScriptSpawn)?;
            let (stderr, err) = crate::overlapped_output().map_err(Error::ScriptSpawn)?;
            command.stdout(out).stderr(err);
            (stdout, stderr)
        };
        // Dropping the guard kills and reaps the child on every early return.
        #[cfg(unix)]
        let mut child = ChildGuard(command.spawn().map_err(Error::ScriptSpawn)?);
        #[cfg(windows)]
        let mut child = {
            let mut command = CommandWrap::from(command);
            // JobObject must know these flags rather than overwrite the
            // CREATE_NO_WINDOW policy of `new_command` while suspending it.
            command
                .wrap(CreationFlags(
                    windows::Win32::System::Threading::CREATE_NO_WINDOW,
                ))
                .wrap(JobObject);
            ChildGuard(command.spawn().map_err(Error::ScriptSpawn)?)
        };
        #[cfg(unix)]
        let group = rustix::process::Pid::from_child(&child.0);
        #[cfg(unix)]
        let pipes = (
            child.0.stdin.take(),
            child.0.stdout.take(),
            child.0.stderr.take(),
        );
        #[cfg(windows)]
        let pipes = (child.0.stdin().take(), Some(stdout), Some(stderr));
        let (Some(stdin), Some(stdout), Some(stderr)) = pipes else {
            return Err(Error::ScriptIo(ErrorKind::BrokenPipe.into()));
        };
        let progress = Progress {
            start: Instant::now(),
            last: AtomicU64::new(0),
        };
        let failed = AtomicBool::new(false);
        let wakeup = (Mutex::new(0u8), Condvar::new());
        let signal = || {
            let (lock, cvar) = &wakeup;
            let mut done = lock.lock().unwrap_or_else(PoisonError::into_inner);
            *done = done.saturating_add(1);
            cvar.notify_all();
        };
        let watch = |result: Result<u64>| {
            if result.is_err() {
                failed.store(true, Ordering::Release);
            }
            signal();
            result
        };
        thread::scope(|scope| {
            let feeder = scope.spawn(|| watch(feed(input, stdin, &progress).map(|()| 0)));
            let drainer = scope.spawn(|| watch(drain(stdout, output, limits.output, &progress)));
            let stderr = scope.spawn(|| {
                let result = tail(stderr, &progress);
                signal();
                result
            });
            let stopped = loop {
                if cancelled.load(Ordering::Acquire) {
                    break Some(Error::ScriptCancelled);
                }
                if failed.load(Ordering::Acquire) {
                    // The worker's own error is reported after joining.
                    break None;
                }
                if progress.idle() >= limits.idle {
                    break Some(Error::ScriptTimeout);
                }
                #[cfg(unix)]
                let exited = child.0.try_wait();
                #[cfg(windows)]
                let exited = child.try_wait();
                match exited {
                    Ok(Some(_))
                        if feeder.is_finished()
                            && drainer.is_finished()
                            && stderr.is_finished() =>
                    {
                        break None;
                    }
                    Err(error) => break Some(Error::ScriptIo(error)),
                    _ => {}
                }
                let (lock, cvar) = &wakeup;
                let done = lock.lock().unwrap_or_else(PoisonError::into_inner);
                if *done >= 3 {
                    drop(done);
                    thread::sleep(Duration::from_millis(1));
                } else {
                    let _ = cvar.wait_timeout(done, POLL);
                }
            };
            #[cfg(unix)]
            if stopped.is_some() || failed.load(Ordering::Acquire) {
                let _ = rustix::process::kill_process_group(group, rustix::process::Signal::KILL);
                let _ = child.0.kill();
            }
            #[cfg(unix)]
            let status = child.0.wait();
            // Ending the job always, even after a clean exit, ends any
            // descendant still holding a pipe, so a finished one-shot job is
            // never stranded behind it.
            #[cfg(windows)]
            let status = child.stop();
            // Pipes close once the child is gone, so every worker terminates.
            let status = status.map_err(Error::ScriptIo)?;
            let fed = feeder.join().map_err(|_| Error::ScriptWorker)?;
            let drained = drainer.join().map_err(|_| Error::ScriptWorker)?;
            let stderr = stderr.join().map_err(|_| Error::ScriptWorker)?;
            if let Some(error) = stopped {
                return Err(error);
            }
            fed?;
            let written = drained?;
            if !status.success() {
                return Err(Error::ScriptExit {
                    status,
                    stderr: diagnostic(&stderr.unwrap_or_default()),
                });
            }
            Ok(written)
        })
    }

    #[cfg(all(test, unix))]
    #[allow(clippy::unwrap_used, clippy::expect_used)]
    mod tests {
        include!("script_tests.rs");
    }
}
