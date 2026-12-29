//! Waiting for this computer to be less busy (`sheprd chat watch cpu` and
//! `sheprd chat watch memory`): use is read every few seconds, only while a chat waits, and the agent is
//! woken once, when its average falls below what the agent asked for or has
//! not for a day.

use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

use sheprd_chat_protocol::{
    RailTone,
    load_watch::{BELOW, LIFETIME_HOURS, LoadListed, LoadNews, Metric, SECONDS},
};

/// How often use is read.
pub(super) const EVERY: Duration = Duration::from_secs(5);
/// How often the figure the rail shows changes, as each change goes to every
/// client.
const SHOW: Duration = Duration::from_secs(30);
/// How long a watch lasts.
pub(super) const LIFETIME: Duration = Duration::from_secs(LIFETIME_HOURS as u64 * 60 * 60);

/// Reads the share in use, in percent; `None` when the system does not say.
/// For the CPU that is since its last call.
pub(crate) type Sample = Box<dyn FnMut() -> Option<f32> + Send>;

/// The system's own figure for `metric`.
pub(super) fn system(metric: Metric) -> Sample {
    match metric {
        Metric::Cpu => cpu(),
        Metric::Memory => memory(),
    }
}

/// Counted as the app's own gauges count it, without droppable caches.
fn memory() -> Sample {
    let mut system = None;
    Box::new(move || {
        let system = system.get_or_insert_with(sysinfo::System::new);
        system.refresh_memory();
        // Without a total the use is unknown, which is not free.
        let total = system.total_memory();
        (total > 0).then(|| (system.used_memory() as f64 / total as f64 * 100.) as f32)
    })
}

fn cpu() -> Sample {
    let mut system = None;
    Box::new(move || {
        let system = system.get_or_insert_with(sysinfo::System::new);
        system.refresh_cpu_usage();
        // Without cores the use reads as zero, which is not idle.
        (!system.cpus().is_empty()).then(|| system.global_cpu_usage())
    })
}

pub(crate) struct LoadWatch {
    metric: Metric,
    sample: Sample,
    waiting: Option<Waiting>,
    /// News the chat has yet to take, and when to offer it.
    pending: Option<(Instant, LoadNews)>,
}

struct Waiting {
    below: u8,
    seconds: u32,
    since: Instant,
    next: Instant,
    /// When the last reading was taken, from which the next one covers.
    read: Instant,
    /// The newest readings that cover `seconds`, each with the time it does.
    readings: VecDeque<(Duration, f32)>,
    /// What the rail shows, and since when.
    shown: Option<(Instant, Option<u8>)>,
}

impl LoadWatch {
    pub(crate) fn new(metric: Metric, sample: Sample) -> Self {
        Self {
            metric,
            sample,
            waiting: None,
            pending: None,
        }
    }

    /// Waits for use to average under `below` percent over `seconds`,
    /// in place of what it waited for before.
    pub(crate) fn watch(&mut self, below: u8, seconds: u32, now: Instant) {
        // The next reading covers the time from here.
        let _ = (self.sample)();
        self.pending = None;
        self.waiting = Some(Waiting {
            below: below.clamp(*BELOW.start(), *BELOW.end()),
            seconds: seconds.clamp(*SECONDS.start(), *SECONDS.end()),
            since: now,
            next: now + EVERY,
            read: now,
            readings: VecDeque::new(),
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

    /// Reads the use when that is due, and returns the news due by `now`,
    /// which ends the watch.
    pub(crate) fn poll(&mut self, now: Instant) -> Option<LoadNews> {
        if let Some(waiting) = &mut self.waiting
            && now >= waiting.next
        {
            waiting.next = now + EVERY;
            let news = waiting.take(self.metric, (self.sample)(), now);
            if let Some(news) = news {
                self.waiting = None;
                self.pending = Some((now, news));
            }
        }
        self.pending
            .take_if(|(at, _)| now >= *at)
            .map(|(_, news)| news)
    }

    /// Takes back `news`, which the chat could not take, to offer at `at`.
    pub(crate) fn hold(&mut self, news: LoadNews, at: Instant) {
        self.pending = Some((at, news));
    }

    /// The watch as the rail lists it.
    pub(crate) fn listed(&self) -> Option<LoadListed> {
        let waiting = self.waiting.as_ref()?;
        let (status, tone) = match waiting.shown {
            None => ("measuring\u{2026}".to_owned(), RailTone::Muted),
            Some((_, None)) => (
                format!("cannot read {} use", self.metric.name()),
                RailTone::Warning,
            ),
            Some((_, Some(percent))) => (format!("now {percent}%"), RailTone::Accent),
        };
        Some(LoadListed {
            metric: self.metric,
            below: waiting.below,
            status,
            tone,
        })
    }
}

impl Waiting {
    /// Takes one reading; the news that ends the watch, if any.
    fn take(&mut self, metric: Metric, reading: Option<f32>, now: Instant) -> Option<LoadNews> {
        let reading = reading.filter(|percent| percent.is_finite());
        let span = now.saturating_duration_since(self.read);
        self.read = now;
        if self
            .shown
            .is_none_or(|(at, _)| now.saturating_duration_since(at) >= SHOW)
        {
            self.shown = Some((now, reading.map(whole)));
        }
        let expired = now.saturating_duration_since(self.since) >= LIFETIME;
        let busy = expired.then_some(LoadNews::StayedBusy {
            metric,
            below: self.below,
        });
        let Some(reading) = reading else {
            // An average over a gap would say more than was read.
            self.readings.clear();
            return busy;
        };
        self.readings.push_back((span, reading));
        let below = f32::from(self.below);
        let average = self.average();
        // A computer busy again is not free, whatever the average says.
        if let Some(average) = average
            && average < below
            && reading < below
        {
            return Some(LoadNews::Fell {
                metric,
                // Rounded down, as 39.6% must not read as 40% under 40%.
                average: average.clamp(0., 100.) as u8,
                seconds: self.seconds,
                below: self.below,
            });
        }
        busy
    }

    /// The average over the last `seconds`, dropping what is older; `None`
    /// until the readings cover them. A reading that began before them
    /// counts for its part within.
    fn average(&mut self) -> Option<f32> {
        let window = Duration::from_secs(self.seconds.into());
        let mut left = window;
        let mut sum = 0.;
        let mut used = 0;
        for (span, percent) in self.readings.iter().rev() {
            let part = left.min(*span);
            sum += percent * part.as_secs_f32();
            left -= part;
            used += 1;
            if left.is_zero() {
                break;
            }
        }
        if !left.is_zero() {
            return None;
        }
        self.readings.drain(..self.readings.len() - used);
        Some(sum / window.as_secs_f32())
    }
}

fn whole(percent: f32) -> u8 {
    percent.clamp(0., 100.).round() as u8
}

/// What the agent reads of `news`.
pub(crate) fn words(news: LoadNews) -> String {
    let (LoadNews::Fell { metric, .. } | LoadNews::StayedBusy { metric, .. }) = news;
    format!("{news}\n\n{}", metric.footer())
}
