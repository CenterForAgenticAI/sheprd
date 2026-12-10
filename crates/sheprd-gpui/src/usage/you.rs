//! The Usage section's You page: the person's own use, folded from the
//! traces index (prompts, hours, streaks, devices) with what the app
//! counted itself (clicks, keys, pointer, commands), read off the UI thread
//! at most once a minute, or when the span changes. The summary shown stays
//! until the next one arrives, so switching never blanks the page.

use crate::{
    SheprdWindow,
    capacity::{Page, View},
    traces::service::Service,
};
use gpui::{Context, Task};
use sheprd_traces::habits::{
    Query, Range, Summary,
    counts::{Counts, POINTS_PER_METER},
};
use std::{
    sync::Arc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

mod draw;
#[cfg(feature = "integration-test")]
pub(crate) mod native;
mod parts;
mod share;

/// How often a page left open reads again.
const REFRESH: Duration = Duration::from_secs(60);

/// What the page shows and what it is reading.
#[derive(Default)]
pub(crate) struct You {
    pub summary: Option<Arc<Summary>>,
    pub error: Option<String>,
    /// The day of the chart under the pointer.
    pub hovered: Option<usize>,
    read: Option<Task<()>>,
    /// What the last read was for and when it ended, whether it succeeded
    /// or failed, so a failing read waits as long as a good one.
    attempted: Option<(Range, Instant)>,
    /// Drawing the share card, while it lasts.
    sharing: Option<Task<()>>,
}

impl You {
    pub(crate) fn updating(&self) -> bool {
        self.read.is_some()
    }

    /// Shows `summary` as if just read for `range`, for native captures
    /// that must not read a person's sessions.
    #[cfg(feature = "integration-test")]
    pub(crate) fn fixture(&mut self, summary: Arc<Summary>, range: Range) {
        self.summary = Some(summary);
        self.attempted = Some((range, Instant::now() + Duration::from_secs(24 * 3600)));
        self.read = None;
    }
}

/// Whether `range` should be read now, given the last read that ended.
fn due(attempted: Option<&(Range, Instant)>, range: Range, now: Instant) -> bool {
    attempted.is_none_or(|(last, at)| *last != range || now.duration_since(*at) >= REFRESH)
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as i64)
}

/// The viewer's offset from UTC, so days start at local midnight.
fn offset_ms() -> i64 {
    i64::from(chrono::Local::now().offset().local_minus_utc()) * 1000
}

/// `summary` with the app's saved counts for its span, read off the UI
/// thread. Counts that do not read leave the app's numbers empty.
fn with_counts(mut summary: Summary, query: &Query) -> Summary {
    if let Some(counts) = Counts::path().and_then(|path| Counts::load(&path).ok()) {
        summary.app = counts.totals(&query.date(query.since), &query.date(query.until));
    }
    summary
}

impl SheprdWindow {
    pub(crate) fn usage_you_shown(&self) -> bool {
        self.machines.view.page == Page::You
    }

    /// Reads the summary when the page is new, its span changed, or a
    /// minute passed; one read at a time.
    pub(crate) fn poll_usage_you(&mut self, cx: &mut Context<Self>) {
        let range = self.machines.view.you_span;
        let you = &self.usage_you;
        if you.read.is_some() || !due(you.attempted.as_ref(), range, Instant::now()) {
            return;
        }
        let Some(readers) = cx.try_global::<Service>().and_then(Service::read_pool) else {
            return;
        };
        let query = Query::ending(range, now_ms(), offset_ms(), None);
        let read = cx.background_executor().spawn(async move {
            readers
                .with_read_only(|store| store.habits(&query))
                .map(|summary| {
                    with_counts(summary.unwrap_or_else(|| Summary::empty(&query)), &query)
                })
        });
        self.usage_you.read = Some(cx.spawn(async move |this, cx| {
            let result = read.await;
            let _ = this.update(cx, |this, cx| {
                let you = &mut this.usage_you;
                you.read = None;
                you.attempted = Some((range, Instant::now()));
                match result {
                    Ok(summary) => {
                        if you.summary.as_ref().map(|shown| shown.range) != Some(range) {
                            you.hovered = None;
                        }
                        you.summary = Some(Arc::new(summary));
                        you.error = None;
                    }
                    Err(error) => you.error = Some(error.to_string()),
                }
                // The span changed while this one was read.
                if this.usage_you_shown() {
                    this.poll_usage_you(cx);
                }
                cx.notify();
            });
        }));
    }

    /// Reads the summary again now, as the Refresh button asks.
    pub(super) fn refresh_usage_you(&mut self, cx: &mut Context<Self>) {
        self.usage_you.attempted = None;
        if self.usage_you_shown() {
            self.poll_usage_you(cx);
        }
    }

    pub(super) fn set_usage_you_span(&mut self, you_span: Range, cx: &mut Context<Self>) {
        let view = self.machines.view;
        self.set_machines_view(View { you_span, ..view }, cx);
        self.poll_usage_you(cx);
    }

    pub(super) fn hover_usage_you_day(&mut self, day: Option<usize>, cx: &mut Context<Self>) {
        if self.usage_you.hovered != day {
            self.usage_you.hovered = day;
            cx.notify();
        }
    }
}

/// The app's counts with what it counted since it last saved, so a click
/// shows at once rather than a minute later.
pub(super) fn app_now(summary: &Summary) -> sheprd_traces::habits::counts::Totals {
    let mut app = summary.app.clone();
    let pending = crate::habits::pending();
    app.clicks += pending.clicks;
    app.keys += pending.keys;
    app.shortcuts += pending.shortcuts;
    app.pointer_meters += pending.pointer / POINTS_PER_METER;
    if app.since.is_none() && !pending.is_empty() {
        app.since = Some(chrono::Local::now().date_naive().to_string());
    }
    app
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_read_waits_as_long_as_a_good_one() {
        let now = Instant::now();
        assert!(due(None, Range::Month, now));
        let just = (Range::Month, now);
        assert!(!due(Some(&just), Range::Month, now));
        assert!(due(Some(&just), Range::Month, now + REFRESH));
        assert!(due(Some(&just), Range::Year, now));
    }
}
