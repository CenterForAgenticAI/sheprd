//! The app's one traces watcher: a thread that keeps this computer's index
//! of agent sessions current as agents write (`sheprd_traces::watch`) and
//! leaves the latest snapshot in a mailbox. Windows look at the mailbox's
//! generation every tick, so a new message shows within a frame of being
//! indexed; only the newest snapshot is kept, never a queue of them.

use super::host_filter;
use super::replication;
use sheprd_client::device_tags::TaggedHost;
use sheprd_client::herdr::AgentKind;
use sheprd_traces::{
    Activity, Host, Session, Settings, Store, StoreReadPool, StoreWriter, StoreWriterHandle,
    WatchControl, redact::Redactor,
};
use std::{
    ops::ControlFlow,
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

/// How far back the chart can look.
pub(crate) const HISTORY_DAYS: i64 = 365;
const DAY_MS: i64 = 24 * 60 * 60 * 1000;

/// What the index held after a pass.
#[derive(Clone, Debug, Default)]
pub(crate) struct Snapshot {
    /// Most recently updated first, at most [`sheprd_traces::MAX_LIMIT`].
    pub sessions: Vec<Session>,
    pub hosts: Vec<TaggedHost>,
    pub local_host: Option<String>,
    pub routes: std::collections::BTreeMap<String, String>,
}

/// The watcher's state as windows see it.
#[derive(Clone, Debug)]
pub(crate) enum Status {
    Starting,
    Ready(Arc<Snapshot>),
    /// The index could not be opened or watched; why, for display.
    Failed(String),
}

pub(super) struct Mailbox {
    status: Mutex<Status>,
    generation: AtomicU64,
}

impl Mailbox {
    pub(super) fn put(&self, status: Status) {
        if let Ok(mut slot) = self.status.lock() {
            *slot = status;
        }
        self.generation.fetch_add(1, Ordering::Release);
    }

    pub(super) fn changed(&self) {
        self.generation.fetch_add(1, Ordering::Release);
    }
}

/// The global that owns the watcher thread; dropping it stops the thread.
pub(crate) struct Service {
    mailbox: Arc<Mailbox>,
    readers: Option<StoreReadPool>,
    replication: replication::Replication,
    settings: Settings,
    stop: Arc<WatchControl>,
    worker: Option<thread::JoinHandle<()>>,
    tags: host_filter::Publisher,
    writer: Arc<Mutex<Option<StoreWriterHandle>>>,
}

impl gpui::Global for Service {}

impl Drop for Service {
    fn drop(&mut self) {
        if !self.stop.stopped() {
            self.stop.cancel();
        }
    }
}

impl Service {
    pub(crate) fn follow_settings(cx: &mut gpui::App) {
        cx.on_app_quit(|cx| {
            let worker = if cx.has_global::<Self>() {
                let service = cx.global_mut::<Self>();
                service.stop.shutdown();
                service.worker.take()
            } else {
                None
            };
            cx.background_executor().spawn(async move {
                if let Some(worker) = worker {
                    let _ = worker.join();
                }
            })
        })
        .detach();
        // An invalid startup file must not silently turn sharing back on.
        let initial = cx.global::<crate::app::InitialAppearance>();
        if initial.error.is_none() {
            let settings = initial.config.traces;
            Self::configure(cx, settings);
        }
        crate::config::watch::follow(cx, "traces", |config| config.traces, Self::configure)
            .detach();
    }

    fn configure(cx: &mut gpui::App, settings: Settings) {
        let mut generation = 1;
        if let Some(service) = cx.try_global::<Self>() {
            if service.settings == settings {
                return;
            }
            generation = service.generation() + 1;
            cx.remove_global::<Self>();
        }
        if !settings.enabled {
            Self::tidy();
            return;
        }
        // Pure environment/path resolution; opening the file stays on workers.
        let index_path = sheprd_traces::path();
        let readers = index_path.as_ref().map(StoreReadPool::new);
        let worker_path = index_path;
        let mailbox = Arc::new(Mailbox {
            status: Mutex::new(Status::Starting),
            generation: AtomicU64::new(generation),
        });
        let stop = Arc::new(WatchControl::default());
        let writer = Arc::new(Mutex::new(None));
        let (shared, flag, writer_slot) = (mailbox.clone(), stop.clone(), writer.clone());
        let started = thread::Builder::new()
            .name("sheprd-traces".into())
            .spawn(move || {
                let watched = flag.while_busy(|| {
                    run(
                        &shared,
                        &flag,
                        worker_path.as_deref(),
                        &writer_slot,
                        settings,
                    )
                });
                if let Err(error) = watched {
                    tracing::warn!(%error, "traces watcher stopped");
                    shared.put(Status::Failed(error.to_string()));
                }
            });
        if let Err(error) = &started {
            mailbox.put(Status::Failed(error.to_string()));
        }
        let cancelled = stop.clone();
        cx.set_global(Self {
            settings,
            mailbox,
            readers,
            replication: Default::default(),
            stop,
            worker: started.ok(),
            tags: Default::default(),
            writer,
        });
        cx.spawn(async move |cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                if cancelled.stopped() {
                    break;
                }
                cx.update(|cx| {
                    use gpui::BorrowAppContext as _;
                    let wanted = settings.replicate.then(|| replication::wanted(cx));
                    let status = cx.global::<Self>().status();
                    let tags = host_filter::wanted(cx, &status);
                    cx.update_global::<Self, _>(|service, _| {
                        let writer = service.writer_handle();
                        let readers = service.readers.as_ref();
                        if let Some(wanted) = wanted {
                            service.replication.poll(
                                wanted,
                                &service.mailbox,
                                writer.as_ref(),
                                readers,
                            );
                        }
                        service
                            .tags
                            .poll(tags, &service.mailbox, writer.as_ref(), readers);
                    });
                });
            }
        })
        .detach();
    }

    /// Nothing opens the index while Traces is off, so an oversized one from
    /// an older version is cleaned up here instead. Once per run is enough:
    /// settings reload often, and turning Traces on cleans up as it opens.
    fn tidy() {
        static STARTED: AtomicBool = AtomicBool::new(false);
        if STARTED.swap(true, Ordering::Relaxed) {
            return;
        }
        let Some(path) = sheprd_traces::path() else {
            return;
        };
        let started = thread::Builder::new()
            .name("sheprd-traces-tidy".into())
            .spawn(move || {
                let _watcher = WATCHER
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                if let Err(error) = Store::tidy(&path) {
                    tracing::warn!(%error, "could not clean up the Traces index");
                }
            });
        if let Err(error) = started {
            tracing::warn!(%error, "could not start cleaning up the Traces index");
        }
    }

    /// Changes each time the status does.
    pub(crate) fn generation(&self) -> u64 {
        self.mailbox.generation.load(Ordering::Acquire)
    }

    pub(crate) fn status(&self) -> Status {
        self.mailbox
            .status
            .lock()
            .map(|status| status.clone())
            .unwrap_or(Status::Starting)
    }

    pub(super) fn peers(&self) -> Vec<replication::Report> {
        self.replication.reports()
    }

    pub(crate) fn read_pool(&self) -> Option<StoreReadPool> {
        self.readers.clone()
    }

    /// Capture the time before scheduling the write. A close can race
    /// startup while the indexer is still opening the database.
    pub(crate) fn record_chat_close(cx: &gpui::App, chat: sheprd_traces::ChatClose) {
        let Some(service) = cx.try_global::<Self>() else {
            return;
        };
        let Some(pool) = service.read_pool() else {
            return;
        };
        let settings = service.settings;
        let writer = service.writer_handle();
        let at = chrono::Utc::now().timestamp_millis();
        cx.background_executor()
            .spawn(async move {
                let chat = chat.prepare(&Redactor::new(std::env::home_dir().as_deref()), at);
                let save = move |store: &mut Store| chat.close(store);
                let result = match writer {
                    Some(writer) => writer.write_high(save),
                    None => Store::open_with_settings(pool.path(), settings)
                        .and_then(|mut store| save(&mut store)),
                };
                if let Err(error) = result {
                    tracing::warn!(%error, "could not record a closed chat");
                }
            })
            .detach();
    }

    fn writer_handle(&self) -> Option<StoreWriterHandle> {
        self.writer
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    #[cfg(any(test, feature = "integration-test"))]
    pub(crate) fn fixture(
        path: std::path::PathBuf,
        snapshot: Snapshot,
    ) -> (Self, impl Fn(Snapshot)) {
        let mailbox = Arc::new(Mailbox {
            status: Mutex::new(Status::Ready(Arc::new(snapshot))),
            generation: AtomicU64::new(1),
        });
        let shared = mailbox.clone();
        (
            Self {
                settings: Settings::default(),
                mailbox,
                readers: Some(StoreReadPool::new(path)),
                replication: Default::default(),
                stop: Arc::new(WatchControl::default()),
                worker: None,
                tags: Default::default(),
                writer: Arc::new(Mutex::new(None)),
            },
            move |snapshot| shared.put(Status::Ready(Arc::new(snapshot))),
        )
    }
}

/// Held by whichever thread has the index open for writing.
static WATCHER: Mutex<()> = Mutex::new(());

fn run(
    mailbox: &Mailbox,
    stop: &WatchControl,
    path: Option<&Path>,
    writer_slot: &Mutex<Option<StoreWriterHandle>>,
    settings: Settings,
) -> sheprd_traces::Result<()> {
    // A config reload cancels the previous watcher without joining on the UI
    // thread. Let it release its writer before a replacement reads cursors.
    let _watcher = WATCHER
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if stop.stopped() {
        return Ok(());
    }
    let path = path.ok_or(sheprd_traces::Error::NoStateDirectory)?;
    let state = path
        .parent()
        .ok_or(sheprd_traces::Error::NoStateDirectory)?;
    let home = std::env::home_dir().ok_or(sheprd_traces::Error::NoStateDirectory)?;
    let mut writer = StoreWriter::from_store(Store::open_with_settings(path, settings)?)?;
    let handle = writer.handle();
    *writer_slot
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(handle.clone());
    let reader = Store::open_read_only(path)?.ok_or(sheprd_traces::Error::NoStateDirectory)?;
    let host = Host::local(state)?;
    let cwd = std::env::current_dir().map_err(|source| sheprd_traces::Error::Io {
        path: ".".into(),
        source,
    })?;
    let roots = sheprd_traces::configured_roots(&home, &cwd, sheprd_client::login_env::var);
    let redactor = Redactor::new(Some(&home));
    // What was indexed before, shown while the first scan runs.
    // Sample before reading so a concurrent commit always triggers another pass.
    let mut version = reader.data_version().ok();
    mailbox.put(Status::Ready(Arc::new(snapshot(&reader)?)));
    let result = stop.watch(
        &reader,
        &handle,
        &host,
        &roots,
        &redactor,
        now,
        |store, tick| {
            if stop.stopped() {
                return ControlFlow::Break(());
            }
            // Idle rescans also pick up writes made by an incoming exchange
            // in another process, even when no local agent file changed.
            let current = store.data_version().ok();
            if matches!(tick, sheprd_traces::Tick::Idle) && current.is_some() && current == version
            {
                return ControlFlow::Continue(());
            }
            match snapshot(store) {
                Ok(snapshot) => {
                    version = current;
                    mailbox.put(Status::Ready(Arc::new(snapshot)));
                }
                Err(error) => tracing::warn!(%error, "traces snapshot failed"),
            }
            ControlFlow::Continue(())
        },
    );
    *writer_slot
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
    drop(reader);
    writer.shutdown_fast(Duration::from_millis(500));
    result
}

pub(crate) fn snapshot(store: &Store) -> sheprd_traces::Result<Snapshot> {
    Ok(Snapshot {
        sessions: store.sessions(None::<AgentKind>, sheprd_traces::MAX_LIMIT)?,
        hosts: store.hosts()?,
        local_host: store.local_host_id()?,
        routes: store
            .sync_peers()?
            .into_iter()
            .filter_map(|peer| Some((peer.route, peer.host_id?)))
            .collect(),
    })
}

/// A visible chart reads today's messages on updates. Refresh the full
/// range once a minute for backfills and when the selected hosts change.
const ACTIVITY_REFRESH: Duration = Duration::from_secs(60);
const ACTIVITY_RETRY: Duration = Duration::from_secs(10);

#[derive(Default)]
pub(super) struct ActivityCache {
    year: Vec<Activity>,
    hosts: Option<Vec<String>>,
    refresh_at: Option<Instant>,
    midnight: Option<i64>,
}

impl ActivityCache {
    /// A failed query or an index still being created has no cached year.
    /// Retry on the visible page's timer even if the watcher stays idle.
    pub(super) fn unavailable(at: Instant) -> Self {
        Self {
            refresh_at: Some(at + ACTIVITY_RETRY),
            ..Self::default()
        }
    }

    pub(super) fn expired(&self, at: Instant) -> bool {
        self.refresh_at.is_some_and(|deadline| at >= deadline)
    }

    pub(super) fn read(
        &mut self,
        store: &Store,
        hosts: Option<Vec<String>>,
        at: Instant,
        now_ms: i64,
    ) -> sheprd_traces::Result<Vec<Activity>> {
        let midnight = now_ms - now_ms.rem_euclid(DAY_MS);
        let ids = hosts
            .as_ref()
            .map(|ids| ids.iter().map(String::as_str).collect::<Vec<_>>());
        if self.expired(at) || self.hosts != hosts || self.midnight != Some(midnight) {
            self.year =
                store.activity_for(now_ms - HISTORY_DAYS * DAY_MS, now_ms, ids.as_deref())?;
            self.hosts = hosts;
            self.midnight = Some(midnight);
            self.refresh_at = Some(at + ACTIVITY_REFRESH);
            return Ok(self.year.clone());
        }
        let today = chrono::DateTime::from_timestamp_millis(midnight)
            .map(|day| day.date_naive().to_string())
            .unwrap_or_default();
        let mut activity: Vec<Activity> = self
            .year
            .iter()
            .filter(|row| row.day != today)
            .cloned()
            .collect();
        activity.extend(store.activity_for(midnight, now_ms, ids.as_deref())?);
        Ok(activity)
    }
}

fn now() -> i64 {
    chrono::Utc::now().timestamp_millis()
}
