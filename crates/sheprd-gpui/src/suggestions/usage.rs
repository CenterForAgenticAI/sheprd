//! The usage spike: today's tokens across every machine against a usual
//! day's, the average of the last week's days that used any, read from the
//! traces index off the UI thread every 15 minutes.

use super::{Action, Kind, Store, Suggestion};
use crate::{SheprdWindow, i18n::fl, traces::service::Service};
use gpui::Context;
use sheprd_traces::usage::summary::{Query, Range, Summary};
use std::time::{Instant, SystemTime};

/// Days with usage before today needed to know what a usual day is.
const MIN_DAYS: usize = 3;
/// The fewest tokens today that can be a spike, so a quiet week's busy
/// hour is not one.
const MIN_TOKENS: i64 = 200_000;

/// How many times a usual day's tokens today's are, when that is at least
/// `ratio`. `days` runs oldest first and ends with today so far.
pub(super) fn spike(days: &[i64], ratio: f32) -> Option<f32> {
    let (today, before) = days.split_last()?;
    let used: Vec<i64> = before
        .iter()
        .copied()
        .filter(|tokens| *tokens > 0)
        .collect();
    if used.len() < MIN_DAYS || *today < MIN_TOKENS {
        return None;
    }
    let usual = used.iter().sum::<i64>() as f64 / used.len() as f64;
    let times = (*today as f64 / usual) as f32;
    (times >= ratio).then_some(times)
}

/// Each day's tokens, oldest first.
fn daily_tokens(summary: &Summary) -> Vec<i64> {
    summary
        .series
        .iter()
        .map(|point| point.agents.iter().map(|agent| agent.tokens).sum())
        .collect()
}

/// The key of the spike on the day starting at `day`.
fn key(day: i64) -> String {
    format!("usage-spike-{day}")
}

/// The suggestion for a spike of `times` a usual day, on the day starting
/// at `day` (Unix milliseconds), so dismissing it quiets that day only.
pub(super) fn suggestion(times: f32, day: i64, now: SystemTime) -> Suggestion {
    Suggestion {
        key: key(day),
        kind: Kind::UsageSpike,
        title: fl!("suggestions-usage-title"),
        reason: fl!("suggestions-usage-reason", times = format!("{times:.1}")),
        action: Action::Open {
            panel: crate::sidebar::ActivityPanel::Usage,
        },
        at: now,
        hidden_until: None,
    }
}

impl SheprdWindow {
    /// Reads the week's usage when due, and offers the Usage section when
    /// today is unusual. One window reads for the app.
    pub(super) fn poll_usage_spike(&mut self, cx: &mut Context<Self>) {
        let Some(ratio) = self.config.suggestions.spike_ratio() else {
            return;
        };
        let Some(readers) = cx.try_global::<Service>().and_then(Service::read_pool) else {
            return;
        };
        if !Store::update(cx, |store| store.take_usage_read(Instant::now())) {
            return;
        }
        let query = Query::ending(
            Range::Week,
            crate::usage::activity::now_ms(),
            crate::usage::activity::offset_ms(),
            None,
        );
        let read = cx
            .background_executor()
            .spawn(async move { readers.with_read_only(|store| store.usage_summary(&query)) });
        cx.spawn(async move |this, cx| {
            let summary = match read.await {
                Ok(Some(summary)) => summary,
                Ok(None) => return,
                Err(error) => {
                    tracing::debug!(%error, "Cannot read usage for suggestions");
                    return;
                }
            };
            let Some(today) = summary.series.last().map(|point| point.start) else {
                return;
            };
            let offered = spike(&daily_tokens(&summary), ratio)
                .map(|times| suggestion(times, today, SystemTime::now()));
            this.update(cx, |_, cx| {
                // An earlier day's spike no longer says anything about today.
                let changed = Store::update(cx, |store| {
                    let dropped = store.retain_usage_day(&key(today));
                    offered.is_some_and(|offered| store.offer(offered)) || dropped
                });
                if changed {
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }
}
