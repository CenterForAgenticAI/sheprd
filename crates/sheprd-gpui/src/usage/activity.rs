//! The Usage section's Cost and Tokens pages: what agents used over a
//! span, read from the traces index off the UI thread at most once a
//! minute, or when the span or machine changes. The summary shown stays
//! until the next one arrives, so switching never blanks the page.

use crate::{
    SheprdWindow,
    capacity::{Page, View},
    traces::service::Service,
};
use gpui::{Context, Task};
use sheprd_traces::usage::summary::{Query, Range, Summary};
use std::{
    sync::Arc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

mod draw;
pub(crate) mod format;
#[cfg(feature = "integration-test")]
pub(crate) mod native;
pub(super) mod parts;

/// How often a page left open reads the index again.
const REFRESH: Duration = Duration::from_secs(60);

/// What the pages show and what they are reading.
#[derive(Default)]
pub(crate) struct Activity {
    /// Only this machine, by traces host id.
    pub host: Option<String>,
    pub summary: Option<Arc<Summary>>,
    pub error: Option<String>,
    /// The point of the chart under the pointer.
    pub hovered: Option<usize>,
    read: Option<Task<()>>,
    /// What the last read was for and when it ended, whether it succeeded
    /// or failed, so a failing read waits as long as a good one.
    attempted: Option<(Wanted, Instant)>,
    /// The span and machine the summary shown was read for.
    shown: Option<Wanted>,
}

/// The span and machine a read is for.
type Wanted = (Range, Option<String>);

/// Whether `wanted` should be read now, given the last read that ended.
fn due(attempted: Option<&(Wanted, Instant)>, wanted: &Wanted, now: Instant) -> bool {
    attempted.is_none_or(|(last, at)| last != wanted || now.duration_since(*at) >= REFRESH)
}

impl Activity {
    /// Whether a read for something other than what is shown is under way.
    pub(crate) fn updating(&self) -> bool {
        self.read.is_some()
    }

    /// Shows `summary` as if just read for `range` across every machine,
    /// for native captures that must not read a person's sessions.
    #[cfg(feature = "integration-test")]
    pub(crate) fn fixture(&mut self, summary: Arc<Summary>, range: Range) {
        self.summary = Some(summary);
        self.shown = Some((range, None));
        self.host = None;
        self.attempted = Some((
            (range, None),
            Instant::now() + Duration::from_secs(24 * 3600),
        ));
        self.read = None;
    }
}

pub(crate) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as i64)
}

/// The viewer's offset from UTC, so days start at local midnight.
pub(crate) fn offset_ms() -> i64 {
    i64::from(chrono::Local::now().offset().local_minus_utc()) * 1000
}

impl SheprdWindow {
    /// Whether the Usage section shows the Cost or Tokens page.
    pub(crate) fn usage_activity_shown(&self) -> bool {
        matches!(self.machines.view.page, Page::Cost | Page::Tokens)
    }

    /// Reads the summary when the page is new, its span or machine changed,
    /// or a minute passed; one read at a time.
    pub(crate) fn poll_usage_activity(&mut self, cx: &mut Context<Self>) {
        let range = self.machines.view.span;
        let wanted = (range, self.usage_activity.host.clone());
        let activity = &self.usage_activity;
        if activity.read.is_some() || !due(activity.attempted.as_ref(), &wanted, Instant::now()) {
            return;
        }
        let Some(readers) = cx.try_global::<Service>().and_then(Service::read_pool) else {
            return;
        };
        let query = Query::ending(range, now_ms(), offset_ms(), wanted.1.clone());
        let read = cx
            .background_executor()
            .spawn(async move { readers.with_read_only(|store| store.usage_summary(&query)) });
        self.usage_activity.read = Some(cx.spawn(async move |this, cx| {
            let result = read.await;
            let _ = this.update(cx, |this, cx| {
                let activity = &mut this.usage_activity;
                activity.read = None;
                activity.attempted = Some((wanted.clone(), Instant::now()));
                match result {
                    Ok(Some(summary)) => {
                        if activity.shown.as_ref() != Some(&wanted) {
                            activity.hovered = None;
                        }
                        activity.summary = Some(Arc::new(summary));
                        activity.shown = Some(wanted);
                        activity.error = None;
                    }
                    // No index yet: an empty span until the watcher makes one.
                    Ok(None) => {
                        let query = Query::ending(range, now_ms(), offset_ms(), wanted.1.clone());
                        activity.summary = Some(Arc::new(Summary::empty(&query)));
                        activity.shown = Some(wanted);
                    }
                    Err(error) => activity.error = Some(error.to_string()),
                }
                // The span or machine changed while this one was read.
                if this.usage_activity_shown() {
                    this.poll_usage_activity(cx);
                }
                cx.notify();
            });
        }));
    }

    /// Reads the summary again now, as the Refresh button asks.
    pub(super) fn refresh_usage_activity(&mut self, cx: &mut Context<Self>) {
        self.usage_activity.attempted = None;
        if self.usage_activity_shown() {
            self.poll_usage_activity(cx);
        }
    }

    pub(super) fn set_usage_span(&mut self, span: Range, cx: &mut Context<Self>) {
        let view = self.machines.view;
        self.set_machines_view(View { span, ..view }, cx);
        self.poll_usage_activity(cx);
    }

    pub(super) fn set_usage_host(&mut self, host: Option<String>, cx: &mut Context<Self>) {
        self.usage_activity.host = host;
        self.poll_usage_activity(cx);
        cx.notify();
    }

    pub(super) fn hover_usage_point(&mut self, point: Option<usize>, cx: &mut Context<Self>) {
        if self.usage_activity.hovered != point {
            self.usage_activity.hovered = point;
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_read_waits_as_long_as_a_good_one() {
        let now = Instant::now();
        let month: Wanted = (Range::Month, None);
        let week: Wanted = (Range::Week, None);
        assert!(due(None, &month, now));
        // Just read, whatever came of it: not again for a minute.
        let just = (month.clone(), now);
        assert!(!due(Some(&just), &month, now));
        assert!(due(Some(&just), &month, now + REFRESH));
        // Another span or machine is read at once.
        assert!(due(Some(&just), &week, now));
        assert!(due(Some(&just), &(Range::Month, Some("box".into())), now));
    }
}
