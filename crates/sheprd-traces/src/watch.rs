//! Keeps the index current as agents write: the OS reports changed session
//! files and only those are read again, so a new message is indexed within
//! [`SETTLE`] of landing on disk. A full rescan every [`RESCAN`] catches
//! anything a watcher missed (an overflowed queue, a root created later);
//! with nothing new it only compares file sizes.
use crate::{
    Host, Report, Result, Root, Store, StoreWriterHandle,
    redact::Redactor,
    scan::{Backend, Batch, reported_file, session_file, stored},
};
use notify::{RecursiveMode, Watcher};
use std::{
    collections::BTreeSet,
    ops::ControlFlow,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

/// Parse as notifications arrive. Flush the redacted updates at a fixed
/// deadline so a busy file cannot keep delaying its own commit.
pub const SETTLE: Duration = Duration::from_secs(5);
/// How often everything is rescanned, and `changed` hears a heartbeat.
pub const RESCAN: Duration = Duration::from_secs(30);

/// What the watcher has to say after each pass.
#[derive(Debug)]
pub enum Tick<'a> {
    /// Sessions changed; the report names them.
    Changed(&'a Report),
    /// A quiet rescan found nothing new.
    Idle,
}

/// Indexes everything, then follows changes until `stop` is set or
/// `changed` breaks (for example, because its reader went away). `now`
/// reads the current Unix milliseconds.
pub fn watch(
    store: &mut Store,
    host: &Host,
    roots: &[Root],
    redactor: &Redactor,
    stop: &AtomicBool,
    now: impl Fn() -> i64,
    changed: impl FnMut(&Store, Tick<'_>) -> ControlFlow<()>,
) -> Result<()> {
    follow(
        Scan {
            backend: Backend::Direct(store),
            host,
            roots,
            redactor,
            stop,
            control: None,
        },
        now,
        changed,
    )
}

/// Indexes everything and follows changes using a read-only `reader` for file
/// cursor lookups and snapshots while committing changed files through
/// `writer`'s low-priority lane.
#[allow(clippy::too_many_arguments)]
pub fn watch_with_writer(
    reader: &Store,
    writer: &StoreWriterHandle,
    host: &Host,
    roots: &[Root],
    redactor: &Redactor,
    stop: &AtomicBool,
    now: impl Fn() -> i64,
    changed: impl FnMut(&Store, Tick<'_>) -> ControlFlow<()>,
) -> Result<()> {
    follow(
        Scan {
            backend: Backend::Writer {
                reader,
                writer,
                stop: Some(stop),
                cancelled: None,
            },
            host,
            roots,
            redactor,
            stop,
            control: None,
        },
        now,
        changed,
    )
}

/// The pause before trying a busy index again, after its own busy timeout.
const BUSY_RETRY: Duration = Duration::from_millis(250);

/// A desktop watcher can be woken immediately at quit. Reloading settings
/// cancels the pending batch instead, so it cannot use the old sharing policy.
#[derive(Default)]
pub struct WatchControl {
    stopped: AtomicBool,
    cancelled: Arc<AtomicBool>,
    wake: Mutex<Option<mpsc::Sender<notify::Result<notify::Event>>>>,
}

impl WatchControl {
    pub fn stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }

    pub fn shutdown(&self) {
        self.stopped.store(true, Ordering::Release);
        if let Some(wake) = self.wake.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = wake.send(Ok(notify::Event::default()));
        }
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
        self.shutdown();
    }

    /// Runs `watch` again while the index is busy. A helper process can hold
    /// it for longer than a write waits, to upgrade or shrink it, and stopping
    /// for that would leave new sessions out until Sheprd restarts.
    pub fn while_busy(&self, mut watch: impl FnMut() -> Result<()>) -> Result<()> {
        loop {
            match watch() {
                Err(error) if error.is_busy() && !self.stopped() => {
                    tracing::info!(%error, "the Traces index is busy, trying again");
                    std::thread::sleep(BUSY_RETRY);
                }
                result => return result,
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn watch(
        &self,
        reader: &Store,
        writer: &StoreWriterHandle,
        host: &Host,
        roots: &[Root],
        redactor: &Redactor,
        now: impl Fn() -> i64,
        changed: impl FnMut(&Store, Tick<'_>) -> ControlFlow<()>,
    ) -> Result<()> {
        follow(
            Scan {
                backend: Backend::Writer {
                    reader,
                    writer,
                    stop: Some(&self.stopped),
                    cancelled: Some(&self.cancelled),
                },
                host,
                roots,
                redactor,
                stop: &self.stopped,
                control: Some(self),
            },
            now,
            changed,
        )
    }
}

fn follow(
    scan: Scan<'_>,
    now: impl Fn() -> i64,
    changed: impl FnMut(&Store, Tick<'_>) -> ControlFlow<()>,
) -> Result<()> {
    let (sender, events) = mpsc::channel();
    if let Some(control) = scan.control {
        *control.wake.lock().unwrap_or_else(|e| e.into_inner()) = Some(sender.clone());
    }
    let follower = Follower {
        watcher: notify::recommended_watcher(sender)?,
        watched: vec![false; scan.roots.len()],
        parents: BTreeSet::new(),
        aliases: Vec::new(),
    };
    watch_loop(scan, follower, events, now, changed, Instant::now)
}

struct Scan<'a> {
    backend: Backend<'a>,
    host: &'a Host,
    roots: &'a [Root],
    redactor: &'a Redactor,
    stop: &'a AtomicBool,
    control: Option<&'a WatchControl>,
}

fn watch_loop(
    scan: Scan<'_>,
    mut follower: Follower,
    events: mpsc::Receiver<notify::Result<notify::Event>>,
    now: impl Fn() -> i64,
    mut changed: impl FnMut(&Store, Tick<'_>) -> ControlFlow<()>,
    clock: impl Fn() -> Instant,
) -> Result<()> {
    let Scan {
        mut backend,
        host,
        roots,
        redactor,
        stop,
        control,
    } = scan;
    if stop.load(Ordering::Acquire) {
        return Ok(());
    }
    follower.follow(roots);
    let report = backend.index(host, roots, redactor, now())?;
    if tick(backend.store(), &report, &mut changed).is_break() {
        return Ok(());
    }
    let mut rescan_at = clock() + RESCAN;
    while !stop.load(Ordering::Relaxed) {
        let wait = rescan_at.saturating_duration_since(clock());
        match events.recv_timeout(if control.is_some() {
            wait
        } else {
            wait.min(Duration::from_secs(1))
        }) {
            Ok(event) => {
                let mut paths = BTreeSet::new();
                let mut seen = collect(event, roots, &follower.aliases, &mut paths);
                // Access notifications from our own reads need no batch.
                if paths.is_empty() && seen == Seen::Files && clock() < rescan_at {
                    continue;
                }
                let deadline = (clock() + SETTLE).min(rescan_at);
                let mut batch = Batch::default();
                let mut notices = 0;
                loop {
                    for path in std::mem::take(&mut paths) {
                        if stop.load(Ordering::Acquire) {
                            break;
                        }
                        if let Some((root, path)) = reported_file(roots, &path) {
                            batch.prepare(backend.store(), host, root, &path, redactor)?;
                            if batch.full() {
                                batch.commit(&mut backend, host)?;
                            }
                        }
                    }
                    let wait = deadline.saturating_duration_since(clock());
                    if wait.is_zero() || stop.load(Ordering::Acquire) || notices >= 1024 {
                        break;
                    }
                    match events.recv_timeout(if control.is_some() {
                        wait
                    } else {
                        wait.min(Duration::from_millis(250))
                    }) {
                        Ok(event) => {
                            notices += 1;
                            seen = seen.max(collect(event, roots, &follower.aliases, &mut paths));
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    }
                }
                if control.is_some_and(|c| c.cancelled.load(Ordering::Acquire)) {
                    break;
                }
                let mut report = batch.finish(&mut backend, host)?;
                if stop.load(Ordering::Acquire) {
                    break;
                }
                // A newly created root or a missed event may contain other files.
                let rescan = clock() >= rescan_at
                    || seen == Seen::Rescan
                    || (seen == Seen::Parent && follower.follow(roots));
                if rescan {
                    follower.follow(roots);
                    let extra = backend.index(host, roots, redactor, now())?;
                    report.files += extra.files;
                    report.changed += extra.changed;
                    report.events += extra.events;
                    report.skipped.extend(extra.skipped);
                    for id in extra.sessions {
                        if !report.sessions.contains(&id) {
                            report.sessions.push(id);
                        }
                    }
                    rescan_at = clock() + RESCAN;
                }
                let flow = if rescan && report.sessions.is_empty() {
                    changed(backend.store(), Tick::Idle)
                } else {
                    tick(backend.store(), &report, &mut changed)
                };
                if flow.is_break() {
                    break;
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) if clock() >= rescan_at => {
                follower.follow(roots);
                let report = backend.index(host, roots, redactor, now())?;
                let flow = if report.sessions.is_empty() {
                    changed(backend.store(), Tick::Idle)
                } else {
                    tick(backend.store(), &report, &mut changed)
                };
                if flow.is_break() {
                    break;
                }
                rescan_at = clock() + RESCAN;
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    Ok(())
}

/// The OS watches: each root that exists, recursively, and for each root
/// not created yet, its nearest existing parent alone, so the moment an
/// agent first creates its session directory is noticed.
struct Follower {
    watcher: notify::RecommendedWatcher,
    watched: Vec<bool>,
    parents: BTreeSet<PathBuf>,
    /// FSEvents reports canonical paths, even when a configured root uses
    /// an OS alias such as /var -> /private/var. Keep cursor paths unchanged.
    aliases: Vec<Alias>,
}

struct Alias {
    watched: PathBuf,
    configured: PathBuf,
}

fn remember_alias(aliases: &mut Vec<Alias>, path: &Path) {
    if let Ok(watched) = path.canonicalize()
        && watched != path
        && !aliases.iter().any(|alias| alias.configured == path)
    {
        aliases.push(Alias {
            watched,
            configured: path.to_owned(),
        });
    }
}

fn configured_path(path: PathBuf, aliases: &[Alias]) -> PathBuf {
    let Some((alias, suffix)) = aliases
        .iter()
        .filter_map(|alias| {
            path.strip_prefix(&alias.watched)
                .ok()
                .map(|suffix| (alias, suffix))
        })
        .max_by_key(|(alias, _)| alias.watched.components().count())
    else {
        return path;
    };
    alias.configured.join(suffix)
}

impl Follower {
    /// Watches what can be watched now; `true` when a root newly is.
    fn follow(&mut self, roots: &[Root]) -> bool {
        let mut grew = false;
        for (root, watched) in roots.iter().zip(self.watched.iter_mut()) {
            // A database's folder can hold tens of thousands of other files.
            if *watched || stored(root.agent) {
                continue;
            }
            if root.dir.is_dir() {
                *watched = self
                    .watcher
                    .watch(&root.dir, RecursiveMode::Recursive)
                    .is_ok();
                grew |= *watched;
                if *watched {
                    remember_alias(&mut self.aliases, &root.dir);
                }
                continue;
            }
            let Some(parent) = root.dir.ancestors().skip(1).find(|dir| dir.is_dir()) else {
                continue;
            };
            if !self.parents.contains(parent)
                && self
                    .watcher
                    .watch(parent, RecursiveMode::NonRecursive)
                    .is_ok()
            {
                self.parents.insert(parent.to_owned());
                remember_alias(&mut self.aliases, parent);
            }
        }
        grew
    }
}

/// What a batch of watcher events asks for, least to most work.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Seen {
    /// Only the session files collected.
    Files,
    /// Something appeared on the way to a root not created yet.
    Parent,
    /// The watcher lost track: read everything.
    Rescan,
}

fn tick(
    store: &Store,
    report: &Report,
    changed: &mut impl FnMut(&Store, Tick<'_>) -> ControlFlow<()>,
) -> ControlFlow<()> {
    if report.sessions.is_empty() {
        return ControlFlow::Continue(());
    }
    changed(store, Tick::Changed(report))
}

/// Adds the session files `event` names to `paths`, and says whether it
/// asks for more than reading them.
fn collect(
    event: notify::Result<notify::Event>,
    roots: &[Root],
    aliases: &[Alias],
    paths: &mut BTreeSet<PathBuf>,
) -> Seen {
    let Ok(event) = event else {
        return Seen::Rescan;
    };
    if event.need_rescan() {
        return Seen::Rescan;
    }
    // Opening a file is not a change, and the indexer opens every file it
    // reads: following opens would read each file again forever.
    if let notify::EventKind::Access(access) = event.kind
        && access != notify::event::AccessKind::Close(notify::event::AccessMode::Write)
    {
        return Seen::Files;
    }
    let roots = || roots.iter().filter(|root| !stored(root.agent));
    let mut seen = Seen::Files;
    for path in event.paths {
        // Translate only the registered prefix. Canonicalizing each event
        // would follow links inside the root and bypass the no-follow opener.
        let path = configured_path(path, aliases);
        if roots().any(|root| session_file(&root.dir, &path)) {
            paths.insert(path);
        } else if roots().any(|root| root.dir.starts_with(&path)) {
            seen = Seen::Parent;
        }
    }
    seen
}

#[cfg(test)]
mod tests;
