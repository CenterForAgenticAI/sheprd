//! Opt-in, app-wide counts. Only static component names reach the log.
//! Reading a global with interior mutability avoids triggering GPUI observers.

use gpui::{App, Global};
use std::{
    cell::RefCell,
    collections::BTreeMap,
    time::{Duration, Instant},
};

/// Hosted gauge consumers subscribe without invalidating the chat or terminal.
pub(crate) struct LoadChanged;
impl gpui::EventEmitter<LoadChanged> for crate::SheprdWindow {}

const REPORT: Duration = Duration::from_secs(10);

pub(crate) struct Counters {
    since: Instant,
    counts: RefCell<BTreeMap<&'static str, u64>>,
}

impl Global for Counters {}

impl Counters {
    pub(crate) fn install(cx: &mut App) {
        if std::env::var_os("SHEPRD_REDRAW_STATS").is_some_and(|v| v == "1") {
            cx.set_global(Self::new(Instant::now()));
        }
    }

    #[cfg(test)]
    pub(crate) fn enable(cx: &mut gpui::TestAppContext) {
        cx.set_global(Self::new(Instant::now()));
    }

    #[cfg(test)]
    pub(crate) fn get(cx: &App, name: &str) -> u64 {
        cx.global::<Self>()
            .counts
            .borrow()
            .get(name)
            .copied()
            .unwrap_or_default()
    }

    fn new(since: Instant) -> Self {
        Self {
            since,
            counts: RefCell::default(),
        }
    }

    fn take(&mut self, now: Instant) -> BTreeMap<&'static str, u64> {
        self.since = now;
        self.counts.take()
    }
}

pub(crate) fn count(cx: &App, name: &'static str) {
    if let Some(stats) = cx.try_global::<Counters>() {
        *stats.counts.borrow_mut().entry(name).or_default() += 1;
    }
}

/// Piggyback on the existing polling loop so diagnostics never wake the app.
pub(crate) fn tick(cx: &mut App, now: Instant) {
    let Some(stats) = cx.try_global::<Counters>() else {
        return;
    };
    let elapsed = now.saturating_duration_since(stats.since);
    if elapsed >= REPORT {
        let counts = cx.global_mut::<Counters>().take(now);
        tracing::info!(
            elapsed_ms = elapsed.as_millis() as u64,
            ?counts,
            "Sheprd redraw stats"
        );
    }
    count(cx, "poll.window");
}

#[cfg(test)]
mod tests {
    use crate::redraw::{Counters, REPORT, count, tick};
    use std::time::Instant;

    #[gpui::test]
    fn counters_are_opt_in_and_reset_between_reports(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            let now = Instant::now();
            count(cx, "render.body");
            tick(cx, now);
            assert!(!cx.has_global::<Counters>());
            cx.set_global(Counters::new(now));
            tick(cx, now);
            count(cx, "render.body");
            count(cx, "render.body");
            count(cx, "request.load");
            let counts = cx.global::<Counters>().counts.borrow();
            assert_eq!(counts["render.body"], 2);
            assert_eq!(counts["request.load"], 1);
            drop(counts);
            tick(cx, now + REPORT);
            let counts = cx.global::<Counters>().counts.borrow();
            assert_eq!(counts.len(), 1);
            assert_eq!(counts["poll.window"], 1);
        });
    }
}
