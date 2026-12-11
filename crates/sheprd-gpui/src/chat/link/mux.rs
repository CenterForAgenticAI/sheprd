//! One multiplexer per SSH host: `sheprd-acp multiplex` run there over a
//! single channel of the host's stream master, carrying every chat this app
//! attaches on that host (`sheprd_chat_protocol::mux`). A channel per chat
//! would run into sshd's `MaxSessions` on one login, and through a relay,
//! which holds each device key to a few sessions, into refused logins.
//!
//! A host whose `sheprd-acp` predates the subcommand, or that cannot start
//! one, sends no greeting; its chats then dial a channel each, as before,
//! and the multiplexer is tried again later. Everything here blocks, so it
//! runs on a link's reader thread, never the UI thread.

use sheprd_chat_protocol::{
    EndpointId,
    mux::{self, Mux, Priority, Stream},
};
use std::{
    collections::{HashMap, HashSet},
    process::{Child, Command, Stdio},
    sync::{
        Arc, LazyLock, Mutex, PoisonError,
        mpsc::{self, Receiver},
    },
    thread,
    time::{Duration, Instant},
};

/// How long a new multiplexer may take to greet: the host's stream master
/// may be starting (up to 20 s), then the program must start there.
const HELLO_TIMEOUT: Duration = Duration::from_secs(35);
/// After a host's program refused to multiplex, as an older one does, its
/// chats dial one channel each for this long before it is asked again.
const FALLBACK: Duration = Duration::from_secs(10 * 60);
/// After a multiplexer failed to connect or greet in time, as when the host
/// is briefly unreachable, how long its chats dial one channel each.
const RETRY: Duration = Duration::from_secs(30);
/// After a relay host had no shared SSH channel for its multiplexer, how long
/// concurrent chats wait before asking the shared master again.
const NO_SHARED_RETRY: Duration = Duration::from_secs(2);
/// A multiplexer that carries no chat for this long stops, freeing its
/// channel; matched to the SSH master's idle timeout so switching hosts briefly
/// does not respawn `sheprd-acp multiplex`.
const IDLE: Duration = Duration::from_secs(300);
/// How long a multiplexer that ended without greeting has to exit on its
/// own, so its status can tell a refusal from a failed login.
const EXIT_WAIT: Duration = Duration::from_secs(2);
/// The exit status `ssh` reports for its own failures, such as a host it
/// could not reach, as opposed to the remote program's.
const SSH_FAILED: i32 = 255;

static HOSTS: LazyLock<Registry> = LazyLock::new(Registry::default);

/// What opening a stream on a host's multiplexer yielded.
#[derive(Debug)]
pub(super) enum Opened {
    /// Connected over the host's multiplexer.
    Stream(Stream),
    /// Multiplexing is unavailable or full; dial the chat on a channel of its own.
    Direct,
    /// A relay host's shared SSH master has no channel right now; wait rather
    /// than opening a direct relay dial or falling back to per-chat channels.
    WaitForShared,
}

/// Outcome of asking a host's multiplexer for a stream, with timing for logs.
pub(super) struct OpenReport {
    pub(super) opened: Opened,
    pub(super) lock_wait_ms: u64,
    pub(super) started_mux: bool,
    pub(super) mux_streams: usize,
    pub(super) reason: &'static str,
}

/// A stream to `endpoint`'s chat over `host`'s multiplexer with an initial
/// scheduling `priority`, starting the multiplexer if it has none.
pub(super) fn open_with_priority(
    host: &str,
    endpoint: &EndpointId,
    priority: Priority,
) -> OpenReport {
    let generation = sheprd_client::shared_generation(host);
    HOSTS.open_detailed(host, endpoint, priority, generation, || start(host))
}

/// Whether `host`'s chats last reached it over its multiplexer, so as many
/// as it carries may attach. Never waits on a multiplexer starting: the
/// window asks every tick.
pub(in crate::chat) fn multiplexed(host: &str) -> bool {
    HOSTS.multiplexed(host)
}

/// Whether `host`'s remote program explicitly refused multiplexing (an older
/// `sheprd-acp`), so no channel needs to be held in reserve for a multiplexer.
pub(super) fn refused(host: &str) -> bool {
    HOSTS.refused(host)
}

/// Proactively warms `host`'s multiplexer on a background thread when it is
/// not already up, warming, or in backoff for the current SSH connection
/// generation. Never blocks the calling (UI) thread.
pub(in crate::chat) fn prewarm(host: &str) -> bool {
    let generation = sheprd_client::shared_generation(host);
    let owned = host.to_owned();
    HOSTS.prewarm_async(host, generation, move || start(&owned))
}

/// Each host's multiplexer, by SSH target.
#[derive(Default)]
struct Registry {
    hosts: Mutex<HashMap<String, Arc<Mutex<Slot>>>>,
    /// The hosts whose last stream opened on their multiplexer. Kept apart
    /// from the slots, which stay locked while one starts.
    multiplexed: Mutex<HashSet<String>>,
    /// The hosts whose remote program explicitly refused multiplexing.
    refused: Mutex<HashSet<String>>,
    /// `(host, generation)` pairs with a background pre-warm thread in flight.
    warming: Mutex<HashSet<(String, u64)>>,
}

#[derive(Default)]
enum Slot {
    #[default]
    None,
    /// Started under the host's connection `generation`
    /// ([`sheprd_client::shared_generation`]).
    Up { mux: Mux, generation: u64 },
    /// Chats dial on their own until then. `generation` is `Some` for a
    /// transient failure so a reconnect tries the multiplexer again at once,
    /// and `None` when the host's program refused multiplexing.
    Direct {
        until: Instant,
        generation: Option<u64>,
    },
    /// A relay host had no shared SSH channel; wait briefly before asking
    /// again without falling back to direct logins.
    Wait { until: Instant, generation: u64 },
}

/// Why a multiplexer did not start.
#[derive(Debug)]
enum Failed {
    /// The host's program does not multiplex: try again much later.
    Refused,
    /// The connection or the greeting failed: try again soon.
    Unreachable,
    /// A relay host had no shared SSH channel; do not dial directly.
    NoSharedLogin,
}

impl Registry {
    /// Opens a stream on `host`'s multiplexer, starting one with `start`
    /// when there is none, it ended, or it was started under an earlier
    /// connection `generation`: after a reconnect the target may name
    /// another machine, so new chats must not reach the old one. A replaced
    /// multiplexer keeps the chats it carries and ends once they close. A
    /// host's slot stays locked while it starts, so the chats attaching at
    /// once wait for one multiplexer rather than each starting their own.
    fn multiplexed(&self, host: &str) -> bool {
        (self.multiplexed.lock())
            .unwrap_or_else(PoisonError::into_inner)
            .contains(host)
    }

    fn refused(&self, host: &str) -> bool {
        (self.refused.lock())
            .unwrap_or_else(PoisonError::into_inner)
            .contains(host)
    }

    fn set_flags(&self, host: &str, up: bool, refused: bool) {
        let mut multiplexed = (self.multiplexed.lock()).unwrap_or_else(PoisonError::into_inner);
        if up {
            multiplexed.insert(host.to_owned());
        } else {
            multiplexed.remove(host);
        }
        drop(multiplexed);
        let mut refused_hosts = (self.refused.lock()).unwrap_or_else(PoisonError::into_inner);
        if refused {
            refused_hosts.insert(host.to_owned());
        } else {
            refused_hosts.remove(host);
        }
    }

    /// Non-blocking check for whether `host` at `generation` needs a pre-warm
    /// attempt. Returns `false` if already up, starting, or in backoff/wait.
    fn needs_warm(&self, host: &str, generation: u64) -> bool {
        let slot = {
            let hosts = self.hosts.lock().unwrap_or_else(PoisonError::into_inner);
            hosts.get(host).cloned()
        };
        let Some(slot) = slot else {
            return true;
        };
        let Ok(guard) = slot.try_lock() else {
            return false;
        };
        match &*guard {
            // Once a multiplexer has been started for this SSH generation, do
            // not auto-respawn it from the poll loop even if it later ends
            // (idle timeout or a broken/hostile remote that greets and exits).
            // On-demand `open` still restarts an ended mux with normal chat
            // retry backoff, and a new SSH generation prewarms afresh.
            Slot::Up {
                generation: started,
                ..
            } if *started == generation => false,
            Slot::Direct {
                until,
                generation: started,
            } if Instant::now() < *until && started.is_none_or(|started| started == generation) => {
                false
            }
            Slot::Wait {
                until,
                generation: started,
            } if Instant::now() < *until && *started == generation => false,
            _ => true,
        }
    }

    /// Claims a background warm slot for `(host, generation)` without blocking.
    fn try_begin_warm(&self, host: &str, generation: u64) -> bool {
        if !self.needs_warm(host, generation) {
            return false;
        }
        let mut warming = self.warming.lock().unwrap_or_else(PoisonError::into_inner);
        warming.insert((host.to_owned(), generation))
    }

    fn finish_warm(&self, host: &str, generation: u64) {
        let mut warming = self.warming.lock().unwrap_or_else(PoisonError::into_inner);
        warming.remove(&(host.to_owned(), generation));
    }

    /// Starts `host`'s multiplexer if it is not already up or in backoff for
    /// `generation`, returning whether the multiplexer is up afterwards.
    fn warm_with(
        &self,
        host: &str,
        generation: u64,
        start: impl FnOnce() -> Result<Mux, Failed>,
    ) -> bool {
        let (up, refused) = self.warm_on(host, generation, start);
        self.set_flags(host, up, refused);
        up
    }

    fn warm_on(
        &self,
        host: &str,
        generation: u64,
        start: impl FnOnce() -> Result<Mux, Failed>,
    ) -> (bool, bool) {
        let slot = self
            .hosts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(host.to_owned())
            .or_default()
            .clone();
        let mut slot = slot.lock().unwrap_or_else(PoisonError::into_inner);
        match &*slot {
            Slot::Up {
                mux,
                generation: started,
            } if *started == generation => {
                if mux.is_ended() {
                    *slot = Slot::Direct {
                        until: Instant::now() + RETRY,
                        generation: Some(generation),
                    };
                    return (false, false);
                }
                return (true, false);
            }
            Slot::Direct {
                until,
                generation: started,
            } if Instant::now() < *until && started.is_none_or(|started| started == generation) => {
                return (false, started.is_none());
            }
            Slot::Wait {
                until,
                generation: started,
            } if Instant::now() < *until && *started == generation => {
                return (false, false);
            }
            _ => {}
        }
        match start() {
            Ok(mux) if mux.is_ended() => {
                *slot = Slot::Direct {
                    until: Instant::now() + RETRY,
                    generation: Some(generation),
                };
                (false, false)
            }
            Ok(mux) => {
                *slot = Slot::Up { mux, generation };
                (true, false)
            }
            Err(Failed::NoSharedLogin) => {
                *slot = Slot::Wait {
                    until: Instant::now() + NO_SHARED_RETRY,
                    generation,
                };
                (false, false)
            }
            Err(failed) => {
                let (wait, started) = match failed {
                    Failed::Refused => (FALLBACK, None),
                    Failed::Unreachable => (RETRY, Some(generation)),
                    Failed::NoSharedLogin => unreachable!(),
                };
                tracing::info!(
                    host,
                    ?failed,
                    "Chat multiplexer pre-warm ended; chats will dial directly"
                );
                *slot = Slot::Direct {
                    until: Instant::now() + wait,
                    generation: started,
                };
                (false, started.is_none())
            }
        }
    }

    fn prewarm_async(
        &'static self,
        host: &str,
        generation: u64,
        start: impl FnOnce() -> Result<Mux, Failed> + Send + 'static,
    ) -> bool {
        if !self.try_begin_warm(host, generation) {
            return false;
        }
        let host_owned = host.to_owned();
        let spawned = thread::Builder::new()
            .name("herdr-gui-chat-mux-warm".into())
            .spawn(move || {
                struct ClearOnDrop<'a> {
                    registry: &'a Registry,
                    host: String,
                    generation: u64,
                }
                impl Drop for ClearOnDrop<'_> {
                    fn drop(&mut self) {
                        self.registry.finish_warm(&self.host, self.generation);
                    }
                }
                let _guard = ClearOnDrop {
                    registry: self,
                    host: host_owned.clone(),
                    generation,
                };
                let _ = self.warm_with(&host_owned, generation, start);
            });
        if spawned.is_err() {
            self.finish_warm(host, generation);
            return false;
        }
        true
    }

    #[cfg(all(test, unix))]
    fn open(
        &self,
        host: &str,
        endpoint: &EndpointId,
        generation: u64,
        start: impl Fn() -> Result<Mux, Failed>,
    ) -> Opened {
        self.open_detailed(host, endpoint, Priority::High, generation, start)
            .opened
    }

    fn open_detailed(
        &self,
        host: &str,
        endpoint: &EndpointId,
        priority: Priority,
        generation: u64,
        start: impl Fn() -> Result<Mux, Failed>,
    ) -> OpenReport {
        let (report, up, refused) = self.open_on(host, endpoint, priority, generation, start);
        self.set_flags(host, up, refused);
        report
    }

    /// [`Self::open_detailed`], whether the host's multiplexer is up after it
    /// (a full one still is, though this chat dials on its own), and whether
    /// the remote program explicitly refused multiplexing.
    fn open_on(
        &self,
        host: &str,
        endpoint: &EndpointId,
        priority: Priority,
        generation: u64,
        start: impl Fn() -> Result<Mux, Failed>,
    ) -> (OpenReport, bool, bool) {
        let lock_started = Instant::now();
        let slot = self
            .hosts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(host.to_owned())
            .or_default()
            .clone();
        let mut slot = slot.lock().unwrap_or_else(PoisonError::into_inner);
        let lock_wait_ms = super::super::millis_since(lock_started);
        match &*slot {
            Slot::Direct {
                until,
                generation: started,
            } if Instant::now() < *until && started.is_none_or(|started| started == generation) => {
                return (
                    OpenReport {
                        opened: Opened::Direct,
                        lock_wait_ms,
                        started_mux: false,
                        mux_streams: 0,
                        reason: if started.is_none() {
                            "refused_backoff"
                        } else {
                            "direct_backoff"
                        },
                    },
                    false,
                    started.is_none(),
                );
            }
            Slot::Wait {
                until,
                generation: started,
            } if Instant::now() < *until && *started == generation => {
                return (
                    OpenReport {
                        opened: Opened::WaitForShared,
                        lock_wait_ms,
                        started_mux: false,
                        mux_streams: 0,
                        reason: "wait_for_shared",
                    },
                    false,
                    false,
                );
            }
            Slot::Up {
                mux,
                generation: started,
            } if *started == generation => match mux.open_with_priority(endpoint, priority) {
                Ok(stream) => {
                    return (
                        OpenReport {
                            opened: Opened::Stream(stream),
                            lock_wait_ms,
                            started_mux: false,
                            mux_streams: mux.streams(),
                            reason: "opened",
                        },
                        true,
                        false,
                    );
                }
                // Ended since it was last used: start a replacement once below.
                Err(mux::Error::Ended) => {}
                // Full: this chat dials on its own.
                Err(_) => {
                    return (
                        OpenReport {
                            opened: Opened::Direct,
                            lock_wait_ms,
                            started_mux: false,
                            mux_streams: mux.streams(),
                            reason: "mux_full",
                        },
                        true,
                        false,
                    );
                }
            },
            Slot::Up { .. } | Slot::Direct { .. } | Slot::Wait { .. } | Slot::None => {}
        }
        match start() {
            Ok(mux) => {
                let opened = mux.open_with_priority(endpoint, priority);
                let mux_streams = mux.streams();
                *slot = Slot::Up { mux, generation };
                match opened {
                    Ok(stream) => (
                        OpenReport {
                            opened: Opened::Stream(stream),
                            lock_wait_ms,
                            started_mux: true,
                            mux_streams,
                            reason: "opened",
                        },
                        true,
                        false,
                    ),
                    Err(mux::Error::Ended) => (
                        OpenReport {
                            opened: Opened::Direct,
                            lock_wait_ms,
                            started_mux: true,
                            mux_streams: 0,
                            reason: "mux_ended",
                        },
                        false,
                        false,
                    ),
                    Err(_) => (
                        OpenReport {
                            opened: Opened::Direct,
                            lock_wait_ms,
                            started_mux: true,
                            mux_streams,
                            reason: "mux_full",
                        },
                        true,
                        false,
                    ),
                }
            }
            Err(Failed::NoSharedLogin) => {
                *slot = Slot::Wait {
                    until: Instant::now() + NO_SHARED_RETRY,
                    generation,
                };
                (
                    OpenReport {
                        opened: Opened::WaitForShared,
                        lock_wait_ms,
                        started_mux: true,
                        mux_streams: 0,
                        reason: "no_shared_login",
                    },
                    false,
                    false,
                )
            }
            Err(failed) => {
                let (wait, started, reason) = match failed {
                    Failed::Refused => (FALLBACK, None, "start_refused"),
                    Failed::Unreachable => (RETRY, Some(generation), "start_failed"),
                    Failed::NoSharedLogin => unreachable!(),
                };
                tracing::info!(host, ?failed, "Chats on this host dial one channel each");
                *slot = Slot::Direct {
                    until: Instant::now() + wait,
                    generation: started,
                };
                (
                    OpenReport {
                        opened: Opened::Direct,
                        lock_wait_ms,
                        started_mux: true,
                        mux_streams: 0,
                        reason,
                    },
                    false,
                    started.is_none(),
                )
            }
        }
    }
}

/// Diagnostic details when starting the host multiplexer fails.
struct SpawnFailure {
    failed: Failed,
    error: String,
    exit_code: Option<i32>,
    said: Option<String>,
}

/// Starts `sheprd-acp multiplex` on `host` over its stream master, and
/// waits for its greeting.
fn start(host: &str) -> Result<Mux, Failed> {
    let asked = Instant::now();
    // Signal v2 capability via environment so older v1 remote binaries ignore
    // it and greet in v1 mode while newer ones negotiate priority + compression.
    let script = format!(
        "export {}={}; {}",
        mux::VERSION_ENV,
        mux::VERSION,
        super::super::remote_program_script("multiplex")
    );
    let ssh_started = Instant::now();
    let (command, channel) =
        match sheprd_client::shared_script_command(host, &script, sheprd_client::SshLane::Stream) {
            Ok(parts) => parts,
            Err(sheprd_client::Error::Ssh(sheprd_client::ssh::Error::Timeout))
                if super::waits_for_shared(host, false) =>
            {
                tracing::info!(
                    host,
                    wait_ms = super::super::millis_since(asked),
                    ssh_wait_ms = super::super::millis_since(ssh_started),
                    "Chat multiplexer waiting for a shared SSH connection"
                );
                return Err(Failed::NoSharedLogin);
            }
            Err(error) => {
                tracing::info!(
                    host,
                    up = false,
                    start_ms = super::super::millis_since(asked),
                    ssh_wait_ms = super::super::millis_since(ssh_started),
                    %error,
                    "Chat multiplexer start"
                );
                return Err(Failed::Unreachable);
            }
        };
    let ssh_wait_ms = super::super::millis_since(ssh_started);
    if channel.is_none()
        && super::waits_for_shared(
            host,
            sheprd_client::rides_own_master(host, sheprd_client::SshLane::Stream),
        )
    {
        tracing::info!(
            host,
            wait_ms = super::super::millis_since(asked),
            ssh_wait_ms,
            "Chat multiplexer waiting for a shared SSH connection"
        );
        return Err(Failed::NoSharedLogin);
    }
    let shared = channel.is_some();
    let hello_started = Instant::now();
    match spawn_with_diagnostics(command, channel) {
        Ok(mux) => {
            let features = mux.negotiated_features();
            tracing::info!(
                host,
                up = true,
                shared,
                priority = features.contains(mux::Features::PRIORITY),
                compression = features.contains(mux::Features::COMPRESSION),
                start_ms = super::super::millis_since(asked),
                ssh_wait_ms,
                hello_ms = super::super::millis_since(hello_started),
                "Chat multiplexer start"
            );
            Ok(mux)
        }
        Err(failure) => {
            tracing::info!(
                host,
                up = false,
                shared,
                failed = ?failure.failed,
                error = %failure.error,
                exit_code = failure.exit_code,
                said = failure.said.as_deref(),
                start_ms = super::super::millis_since(asked),
                ssh_wait_ms,
                hello_ms = super::super::millis_since(hello_started),
                "Chat multiplexer start"
            );
            Err(failure.failed)
        }
    }
}

/// Runs `command` as a multiplexer's transport: its stdin and stdout carry
/// the frames. `keep` (the master's channel) lives until the child is
/// reaped.
#[cfg(all(test, unix))]
fn spawn(command: Command, keep: impl Send + 'static) -> Result<Mux, Failed> {
    spawn_with_diagnostics(command, keep).map_err(|failure| failure.failed)
}

fn spawn_with_diagnostics(
    mut command: Command,
    keep: impl Send + 'static,
) -> Result<Mux, SpawnFailure> {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| SpawnFailure {
            failed: Failed::Unreachable,
            error: error.to_string(),
            exit_code: None,
            said: None,
        })?;
    let tail = child.stderr.take().and_then(super::stderr::Tail::watch);
    let streams = child.stdout.take().zip(child.stdin.take());
    let mux = Mux::client();
    let exited = reaper(mux.clone(), child, keep);
    let Some((stdout, stdin)) = streams else {
        mux.shutdown();
        return Err(SpawnFailure {
            failed: Failed::Unreachable,
            error: "missing_child_stdio".into(), // i18n: data
            exit_code: None,
            said: tail.and_then(super::stderr::Tail::said),
        });
    };
    let receiver = mux.clone();
    let sender = mux.clone();
    let threads = thread::Builder::new()
        .name("herdr-gui-chat-mux-in".into())
        .spawn(move || {
            let _ = receiver.receive_loop(stdout);
        })
        .and_then(|_| {
            thread::Builder::new()
                .name("herdr-gui-chat-mux-out".into())
                .spawn(move || {
                    let _ = sender.send_loop(stdin);
                    sender.shutdown();
                })
        });
    if let Err(error) = threads {
        mux.shutdown();
        return Err(SpawnFailure {
            failed: Failed::Unreachable,
            error: error.to_string(),
            exit_code: None,
            said: tail.and_then(super::stderr::Tail::said),
        });
    }
    match mux.wait_hello(HELLO_TIMEOUT) {
        Ok(_) => Ok(mux),
        Err(error) => {
            mux.shutdown();
            let code = exited
                .and_then(|exited| exited.recv_timeout(EXIT_WAIT * 2).ok())
                .flatten();
            let said = tail.and_then(super::stderr::Tail::said);
            Err(SpawnFailure {
                failed: classify(&error, code),
                error: error.to_string(),
                exit_code: code,
                said,
            })
        }
    }
}

/// Whether a multiplexer that never greeted was refused by the host's
/// program, given how its transport exited.
fn classify(error: &mux::Error, code: Option<i32>) -> Failed {
    match (error, code) {
        (mux::Error::NotMultiplexer | mux::Error::Version(_), Some(code)) if code != SSH_FAILED => {
            Failed::Refused
        }
        _ => Failed::Unreachable,
    }
}

/// A thread that ends the child once `mux` ends or idles, reaps it, and
/// then sends its exit code. `None` when the thread could not start, in
/// which case the child is ended here.
fn reaper(mux: Mux, child: Child, keep: impl Send + 'static) -> Option<Receiver<Option<i32>>> {
    let (sender, exited) = mpsc::sync_channel(1);
    let child = Arc::new(Mutex::new(child));
    let reaped = child.clone();
    let spawned = thread::Builder::new()
        .name("herdr-gui-chat-mux".into())
        .spawn(move || {
            mux.end_when_idle(IDLE);
            let code = reap(&reaped);
            drop(keep);
            let _ = sender.send(code);
        });
    if spawned.is_err() {
        let _ = reap(&child);
        return None;
    }
    Some(exited)
}

/// Gives the child [`EXIT_WAIT`] to exit by itself, kills it otherwise, and
/// returns its exit code; a killed child has none.
fn reap(child: &Mutex<Child>) -> Option<i32> {
    let mut child = child.lock().unwrap_or_else(PoisonError::into_inner);
    let deadline = Instant::now() + EXIT_WAIT;
    while Instant::now() < deadline {
        match child.try_wait() {
            Ok(Some(status)) => return status.code(),
            Ok(None) => thread::sleep(Duration::from_millis(20)),
            Err(_) => break,
        }
    }
    let _ = child.kill();
    child.wait().ok().and_then(|status| status.code())
}

#[cfg(all(test, unix))]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;
