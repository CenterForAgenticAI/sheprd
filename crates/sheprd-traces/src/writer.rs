//! Single prioritized writer thread for `traces.sqlite3`.
//!
//! Inside a running application process, [`StoreWriter`] owns the sole
//! read-write [`Store`] connection so in-process threads never contend on
//! SQLite's write lock. Interactive mutations (such as device-tag publishes)
//! run on the `write_high` lane, which always drains ahead of background
//! `write_low` batches (session scans and peer replication).
//!
//! Every committed write increments a monotonic [`AtomicU64`] generation and
//! notifies registered commit subscribers. At size or age
//! boundaries the writer runs non-blocking `PRAGMA wal_checkpoint(PASSIVE)` to
//! keep WAL growth bounded, and on clean shutdown it runs
//! `PRAGMA wal_checkpoint(TRUNCATE)` without waiting on readers.

use crate::{Error, Result, Store, WalCheckpoint};
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const WAL_CHECKPOINT_BYTES: u64 = 32 * 1024 * 1024;
const WAL_CHECKPOINT_AGE: Duration = Duration::from_secs(5 * 60);
/// A reader may prevent a passive checkpoint from recycling the WAL. Allow
/// another 8 MiB of growth before briefly waiting for the reader to leave.
const PINNED_GROWTH: u64 = 8 * 1024 * 1024;
const RESTART_CHECKPOINT_TIMEOUT: Duration = Duration::from_millis(25);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Priority {
    High,
    Low,
}

type TaskFn = Box<dyn FnOnce(&mut Store, &State) + Send>;

struct Task {
    run: TaskFn,
}

struct Queues {
    high: VecDeque<Task>,
    low: VecDeque<Task>,
    stopped: bool,
    finished: bool,
}

type Subscriber = Arc<dyn Fn(u64) + Send + Sync>;

struct State {
    queues: Mutex<Queues>,
    wake: Condvar,
    done: Condvar,
    generation: AtomicU64,
    subscribers: Mutex<Vec<(u64, Subscriber)>>,
    next_subscriber: AtomicU64,
}

/// Owns the single in-process read-write [`Store`] worker thread.
///
/// Dropping [`StoreWriter`] drops queued low-priority writes, drains queued
/// high-priority writes, executes a clean `PRAGMA wal_checkpoint(TRUNCATE)`
/// (falling back to `PASSIVE` if a reader is active), and joins the worker.
pub struct StoreWriter {
    state: Arc<State>,
    worker: Option<JoinHandle<()>>,
}

/// Cloneable handle for submitting prioritized writes to [`StoreWriter`].
#[derive(Clone)]
pub struct StoreWriterHandle {
    state: Arc<State>,
}

impl std::fmt::Debug for StoreWriter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StoreWriter")
            .field("generation", &self.generation())
            .finish()
    }
}

impl std::fmt::Debug for StoreWriterHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StoreWriterHandle")
            .field("generation", &self.generation())
            .finish()
    }
}

impl StoreWriter {
    /// Opens `path` (running any pending schema migrations and enabling WAL
    /// mode synchronously) and moves the connection onto the dedicated writer
    /// thread.
    pub fn start(path: &Path) -> Result<Self> {
        let store = Store::open(path)?;
        Self::from_store(store)
    }

    /// Moves an already-opened read-write [`Store`] onto a dedicated writer
    /// thread.
    pub fn from_store(store: Store) -> Result<Self> {
        Self::with_limits(store, WAL_CHECKPOINT_BYTES, WAL_CHECKPOINT_AGE)
    }

    pub(crate) fn with_limits(mut store: Store, bytes: u64, age: Duration) -> Result<Self> {
        // SQLite reuses the allocated file after a passive checkpoint. Count
        // live frames instead of statting its high-water mark after each task.
        // Installing the hook also replaces SQLite's default auto-checkpoint.
        let page_size: u32 = store
            .connection
            .query_row("PRAGMA page_size", [], |row| row.get(0))?;
        let written = Arc::new(AtomicU64::new(0));
        let observed = written.clone();
        store
            .connection
            .wal_hook(Some(move |_: &mut rusqlite::hooks::Wal, frames: i32| {
                observed.store(
                    u64::from(page_size + 24) * frames.max(0) as u64,
                    Ordering::Relaxed,
                );
                Ok(())
            }))?;
        let state = Arc::new(State {
            queues: Mutex::new(Queues {
                high: VecDeque::new(),
                low: VecDeque::new(),
                stopped: false,
                finished: false,
            }),
            wake: Condvar::new(),
            done: Condvar::new(),
            generation: AtomicU64::new(0),
            subscribers: Mutex::new(Vec::new()),
            next_subscriber: AtomicU64::new(1),
        });
        let worker_state = Arc::clone(&state);
        let worker = thread::Builder::new()
            .name("sheprd-traces-writer".into())
            .spawn(move || run_writer(store, &worker_state, &written, bytes, age))
            .map_err(|source| Error::Io {
                path: PathBuf::from("sheprd-traces-writer"),
                source,
            })?;
        Ok(Self {
            state,
            worker: Some(worker),
        })
    }

    /// Clones a handle that can submit high- or low-priority writes from any
    /// thread.
    pub fn handle(&self) -> StoreWriterHandle {
        StoreWriterHandle {
            state: Arc::clone(&self.state),
        }
    }

    /// Monotonic commit generation incremented after every successful write.
    pub fn generation(&self) -> u64 {
        self.state.generation.load(Ordering::Acquire)
    }

    /// Explicitly drains high-priority writes, checkpoints the WAL, and stops
    /// the worker.
    pub fn shutdown(mut self) {
        self.stop_and_join();
    }

    /// Bounded shutdown that drops queued `write_low` work immediately, lets
    /// queued `write_high` mutations and a zero-wait WAL checkpoint finish up
    /// to `timeout`, and then detaches so app quit never hangs on slow I/O.
    pub fn shutdown_fast(&mut self, timeout: Duration) {
        let mut queues = self
            .state
            .queues
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        queues.stopped = true;
        queues.low.clear();
        self.state.wake.notify_all();
        let deadline = Instant::now() + timeout;
        while !queues.finished {
            let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
                break;
            };
            let (guard, wait) = self
                .state
                .done
                .wait_timeout(queues, remaining)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            queues = guard;
            if wait.timed_out() {
                break;
            }
        }
        let finished = queues.finished;
        drop(queues);
        if let Some(worker) = self.worker.take()
            && finished
        {
            let _ = worker.join();
        }
        // When `finished` is false, `worker` was taken and dropped above
        // (detaching the thread) so a subsequent `Drop` cannot block past `timeout`.
    }

    fn stop_and_join(&mut self) {
        {
            let mut queues = self
                .state
                .queues
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            queues.stopped = true;
            queues.low.clear();
        }
        self.state.wake.notify_all();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl Drop for StoreWriter {
    fn drop(&mut self) {
        self.stop_and_join();
    }
}

impl StoreWriterHandle {
    /// Submits an interactive mutation on the strict high-priority lane.
    ///
    /// Always drained ahead of queued `write_low` tasks.
    pub fn write_high<T, F>(&self, op: F) -> Result<T>
    where
        T: Send + 'static,
        F: FnOnce(&mut Store) -> Result<T> + Send + 'static,
    {
        self.submit(Priority::High, op)
    }

    /// Submits a bounded background write batch on the low-priority lane.
    pub fn write_low<T, F>(&self, op: F) -> Result<T>
    where
        T: Send + 'static,
        F: FnOnce(&mut Store) -> Result<T> + Send + 'static,
    {
        self.submit(Priority::Low, op)
    }

    /// Requests a non-blocking passive WAL checkpoint after draining interactive work.
    pub fn wal_checkpoint_passive(&self) -> Result<WalCheckpoint> {
        self.write_low(|store| store.wal_checkpoint_passive())
    }

    /// Current monotonic commit generation.
    pub fn generation(&self) -> u64 {
        self.state.generation.load(Ordering::Acquire)
    }

    /// Registers a wake callback invoked with the new generation after each
    /// successful commit. Returns a subscription token for [`Self::unsubscribe`].
    pub fn subscribe(&self, callback: impl Fn(u64) + Send + Sync + 'static) -> u64 {
        let id = self.state.next_subscriber.fetch_add(1, Ordering::Relaxed);
        let mut subscribers = self
            .state
            .subscribers
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        subscribers.push((id, Arc::new(callback)));
        id
    }

    /// Removes a previously registered commit subscriber.
    pub fn unsubscribe(&self, id: u64) {
        let mut subscribers = self
            .state
            .subscribers
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        subscribers.retain(|(entry_id, _)| *entry_id != id);
    }

    fn submit<T, F>(&self, priority: Priority, op: F) -> Result<T>
    where
        T: Send + 'static,
        F: FnOnce(&mut Store) -> Result<T> + Send + 'static,
    {
        let (reply_tx, reply_rx) = mpsc::sync_channel(1);
        let task = Task {
            run: Box::new(move |store: &mut Store, state: &State| {
                let result = op(store);
                let ok = result.is_ok();
                if ok {
                    let generation = state.generation.fetch_add(1, Ordering::AcqRel) + 1;
                    notify_subscribers(state, generation);
                }
                let _ = reply_tx.send(result);
            }),
        };
        {
            let mut queues = self
                .state
                .queues
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if queues.stopped {
                return Err(Error::WriterStopped);
            }
            match priority {
                Priority::High => queues.high.push_back(task),
                Priority::Low => queues.low.push_back(task),
            }
        }
        self.state.wake.notify_one();
        reply_rx.recv().map_err(|_| Error::WriterStopped)?
    }
}

struct ExitGuard<'a>(&'a State);

impl Drop for ExitGuard<'_> {
    fn drop(&mut self) {
        let mut queues = self
            .0
            .queues
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        queues.stopped = true;
        queues.high.clear();
        queues.low.clear();
        queues.finished = true;
        drop(queues);
        self.0.done.notify_all();
    }
}

fn run_writer(mut store: Store, state: &State, written: &AtomicU64, bytes: u64, age: Duration) {
    let _exit = ExitGuard(state);
    let mut deadline: Option<Instant> = None;
    let mut size = 0;
    let mut threshold = bytes;
    let mut pinned = false;
    'worker: loop {
        let task = {
            let mut queues = state.queues.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                if let Some(task) = queues.high.pop_front() {
                    break Some(task);
                }
                if queues.stopped {
                    queues.low.clear();
                    break 'worker;
                }
                // Checkpoint before more background writes, never ahead of
                // an interactive task. An idle dirty WAL still has a deadline.
                let wait = deadline.map(|at| at.saturating_duration_since(Instant::now()));
                if size >= threshold || wait.is_some_and(|d| d.is_zero()) {
                    break None;
                }
                if let Some(task) = queues.low.pop_front() {
                    break Some(task);
                }
                queues = match wait {
                    Some(delay) => {
                        state
                            .wake
                            .wait_timeout(queues, delay)
                            .unwrap_or_else(|e| e.into_inner())
                            .0
                    }
                    None => state.wake.wait(queues).unwrap_or_else(|e| e.into_inner()),
                };
            }
        };
        if let Some(task) = task {
            (task.run)(&mut store, state);
            let committed = written.swap(0, Ordering::Relaxed);
            if committed > 0 {
                size = committed;
                deadline.get_or_insert_with(|| Instant::now() + age);
            }
            continue;
        }
        let result =
            if size >= bytes.saturating_add(PINNED_GROWTH) || (pinned && size >= PINNED_GROWTH) {
                store.wal_checkpoint_restart_bounded(RESTART_CHECKPOINT_TIMEOUT)
            } else {
                store.wal_checkpoint_passive()
            };
        pinned =
            !matches!(result, Ok(cp) if cp.busy == 0 && cp.checkpointed_frames >= cp.log_frames);
        if pinned {
            // Do not spin on a busy database. Retry after growth or on age.
            threshold = size.saturating_add(PINNED_GROWTH);
            deadline = Some(Instant::now() + age);
        } else {
            size = 0;
            threshold = bytes;
            deadline = None;
        }
    }
    let _ = store.wal_checkpoint_truncate_nowait();
}

fn notify_subscribers(state: &State, generation: u64) {
    let callbacks: Vec<Subscriber> = {
        let subscribers = state
            .subscribers
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        subscribers.iter().map(|(_, cb)| Arc::clone(cb)).collect()
    };
    for callback in callbacks {
        callback(generation);
    }
}
