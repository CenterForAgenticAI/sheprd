//! Waiting for free disk space (`sheprd chat watch disk`): what is free on
//! the volume holding the chat's folder is read now and then, only while a
//! chat waits, and the agent is woken once, when enough is or has not been
//! for a day. Each reading has a thread of its own, as a network volume that
//! stopped answering would block the chat.

use std::{
    path::Path,
    sync::{
        Arc,
        mpsc::{self, Receiver, TryRecvError},
    },
    time::{Duration, Instant},
};

use sheprd_chat_protocol::{
    RailTone,
    disk_watch::{DiskListed, DiskNews, FOOTER, FREE_GB, GB},
};

use super::{CHECK, load::LIFETIME};

/// How often free space is read.
pub(super) const EVERY: Duration = Duration::from_secs(30);

/// Reads the bytes free to the user on the volume holding a folder; `None`
/// when the system does not say.
pub(crate) type Read = Arc<dyn Fn(&Path) -> Option<u64> + Send + Sync>;

/// The system's own figure.
#[cfg(unix)]
pub(super) fn system(folder: &Path) -> Option<u64> {
    let volume = rustix::fs::statvfs(folder).ok()?;
    // Some network volumes say zero of everything.
    (volume.f_blocks > 0).then(|| volume.f_bavail.saturating_mul(volume.f_frsize))
}

/// The system's own figure.
#[cfg(not(unix))]
pub(super) fn system(folder: &Path) -> Option<u64> {
    let storage = sysinfo::DiskRefreshKind::nothing().with_storage();
    sysinfo::Disks::new_with_refreshed_list_specifics(storage)
        .list()
        .iter()
        .filter(|disk| disk.total_space() > 0 && folder.starts_with(disk.mount_point()))
        .max_by_key(|disk| disk.mount_point().as_os_str().len())
        .map(sysinfo::Disk::available_space)
}

pub(crate) struct DiskWatch {
    read: Read,
    waiting: Option<Waiting>,
    /// News the chat has yet to take, and when to offer it.
    pending: Option<(Instant, DiskNews)>,
}

struct Waiting {
    wanted: u32,
    since: Instant,
    next: Instant,
    /// The reading under way.
    answer: Option<Receiver<Option<u64>>>,
    /// The last reading, in whole gigabytes.
    shown: Option<Option<u32>>,
}

impl DiskWatch {
    pub(crate) fn new(read: Read) -> Self {
        Self {
            read,
            waiting: None,
            pending: None,
        }
    }

    /// Waits for `wanted` gigabytes to be free, in place of what it waited
    /// for before.
    pub(crate) fn watch(&mut self, wanted: u32, now: Instant) {
        self.pending = None;
        self.waiting = Some(Waiting {
            wanted: wanted.clamp(*FREE_GB.start(), *FREE_GB.end()),
            since: now,
            next: now,
            answer: None,
            shown: None,
        });
    }

    /// Stops waiting; whether it was.
    pub(crate) fn stop(&mut self) -> bool {
        self.pending = None;
        self.waiting.take().is_some()
    }

    pub(super) fn deadline(&self) -> Option<Instant> {
        let reading = self.waiting.as_ref().map(|waiting| waiting.next);
        let offer = self.pending.map(|(at, _)| at);
        reading.into_iter().chain(offer).min()
    }

    /// Reads what is free where `folder` is when that is due, and returns
    /// the news due by `now`, which ends the watch.
    pub(crate) fn poll(&mut self, folder: &Path, now: Instant) -> Option<DiskNews> {
        if let Some(waiting) = &mut self.waiting
            && now >= waiting.next
            && let Some(news) = waiting.look(&self.read, folder, now)
        {
            self.waiting = None;
            self.pending = Some((now, news));
        }
        self.pending
            .take_if(|(at, _)| now >= *at)
            .map(|(_, news)| news)
    }

    /// Takes back `news`, which the chat could not take, to offer at `at`.
    pub(crate) fn hold(&mut self, news: DiskNews, at: Instant) {
        self.pending = Some((at, news));
    }

    /// The watch as the rail lists it.
    pub(crate) fn listed(&self) -> Option<DiskListed> {
        let waiting = self.waiting.as_ref()?;
        let (status, tone) = match waiting.shown {
            None => ("measuring\u{2026}".to_owned(), RailTone::Muted),
            Some(None) => ("cannot read disk space".to_owned(), RailTone::Warning),
            Some(Some(free)) => (format!("now {free} GB"), RailTone::Accent),
        };
        Some(DiskListed {
            free_gb: waiting.wanted,
            status,
            tone,
        })
    }
}

impl Waiting {
    /// Starts a reading, or takes the one under way once it is done; the
    /// news that ends the watch, if any.
    fn look(&mut self, read: &Read, folder: &Path, now: Instant) -> Option<DiskNews> {
        let wanted = self.wanted;
        let expired = now.saturating_duration_since(self.since) >= LIFETIME;
        let full = expired.then_some(DiskNews::StayedFull { wanted });
        self.next = now + CHECK;
        let Some(answer) = &self.answer else {
            self.answer = start(read, folder);
            return full;
        };
        let free = match answer.try_recv() {
            Ok(free) => free,
            Err(TryRecvError::Empty) => return full,
            Err(TryRecvError::Disconnected) => None,
        };
        self.answer = None;
        self.next = now + EVERY;
        // Rounded down, so what is told is free.
        let free = free.map(|bytes| u32::try_from(bytes / GB).unwrap_or(u32::MAX));
        self.shown = Some(free);
        match free {
            Some(free) if free >= wanted => Some(DiskNews::Freed { free, wanted }),
            _ => full,
        }
    }
}

/// One reading on a thread of its own. One that cannot start leaves a
/// closed channel, which reads as unknown.
fn start(read: &Read, folder: &Path) -> Option<Receiver<Option<u64>>> {
    let (sender, answer) = mpsc::channel();
    let read = Arc::clone(read);
    let folder = folder.to_owned();
    let _ = std::thread::Builder::new()
        .name("sheprd-disk".into())
        // A watch that ended has nobody to tell.
        .spawn(move || sender.send(read(&folder)));
    Some(answer)
}

/// What the agent reads of `news`.
pub(crate) fn words(news: DiskNews) -> String {
    format!("{news}\n\n{FOOTER}")
}
