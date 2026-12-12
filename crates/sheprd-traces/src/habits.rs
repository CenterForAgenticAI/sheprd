//! A person's own use, for the Usage screen's You page and the command
//! line: the prompts they sent, when, and from which device, and how long
//! they and their agents worked. It is folded from the traces index on
//! each read, so every session the index already holds counts, back to its
//! oldest ([`Summary::history_since`]). What the agents' logs never held
//! (clicks, keys, pointer travel, commands) the app counts itself, in
//! [`counts`], from the day it first ran with them.
//!
//! The hours are estimates. A prompt counts the time since the previous
//! one as the person's, at most [`ACTIVE_CAP`]; an agent's events count
//! the pauses between them as work, up to [`WORK_GAP`], but not the wait
//! for the next prompt.

#[cfg(feature = "card")]
pub mod card;
pub mod counts;
mod prompt;
pub mod share;

pub use prompt::{Prompt, prompt};

use crate::usage::project;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

const MINUTE: i64 = 60_000;
const DAY: i64 = 24 * 60 * MINUTE;
/// The most time one prompt counts as the person's.
pub const ACTIVE_CAP: i64 = 10 * MINUTE;
/// The longest pause between an agent's events still counted as work.
pub const WORK_GAP: i64 = 10 * MINUTE;
/// The most devices, agents, models, or projects a summary lists.
pub const MAX_SHARES: usize = 12;

/// The span a summary covers: whole local days ending today.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub enum Range {
    #[serde(rename = "7d")]
    Week,
    #[default]
    #[serde(rename = "30d")]
    Month,
    #[serde(rename = "90d")]
    Quarter,
    #[serde(rename = "365d")]
    Year,
}

impl Range {
    pub const ALL: [Self; 4] = [Self::Week, Self::Month, Self::Quarter, Self::Year];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Week => "7d",
            Self::Month => "30d",
            Self::Quarter => "90d",
            Self::Year => "365d",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|range| range.as_str() == text)
    }

    pub fn days(self) -> i64 {
        match self {
            Self::Week => 7,
            Self::Month => 30,
            Self::Quarter => 90,
            Self::Year => 365,
        }
    }
}

/// What to summarize. Times are Unix milliseconds; `offset` is the
/// viewer's offset from UTC in milliseconds, so days start at their
/// midnight.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Query {
    pub range: Range,
    pub since: i64,
    pub until: i64,
    pub offset: i64,
    /// Only this machine's sessions, by host id.
    pub host: Option<String>,
}

impl Query {
    /// `range`'s days up to `now`, today included.
    pub fn ending(range: Range, now: i64, offset: i64, host: Option<String>) -> Self {
        let today = (now + offset).div_euclid(DAY) * DAY - offset;
        Self {
            range,
            since: today - (range.days() - 1) * DAY,
            until: now,
            offset,
            host,
        }
    }

    /// The same number of days just before this span.
    pub fn previous(&self) -> Self {
        let span = self.range.days() * DAY;
        Self {
            since: self.since - span,
            until: (self.until - span).min(self.since - 1),
            ..self.clone()
        }
    }

    /// Which of the span's days `at` falls on.
    fn day(&self, at: i64) -> Option<usize> {
        if at < self.since || at > self.until {
            return None;
        }
        usize::try_from((at - self.since).div_euclid(DAY)).ok()
    }

    fn hour(&self, at: i64) -> usize {
        usize::try_from((at + self.offset).rem_euclid(DAY) / (60 * MINUTE)).unwrap_or(0)
    }

    /// The local date `at` falls on, as `YYYY-MM-DD`.
    pub fn date(&self, at: i64) -> String {
        date(at, self.offset)
    }
}

/// The date `at` falls on at `offset` from UTC, as `YYYY-MM-DD`.
pub fn date(at: i64, offset: i64) -> String {
    chrono::DateTime::from_timestamp_millis(at + offset)
        .map(|time| time.date_naive().to_string())
        .unwrap_or_default()
}

/// Totals of a span.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct Totals {
    pub prompts: i64,
    pub phone_prompts: i64,
    pub image_prompts: i64,
    pub words: i64,
    /// Estimated time the person spent prompting.
    pub active_ms: i64,
    /// Estimated time agents spent working, summed over sessions.
    pub agent_ms: i64,
    /// Sessions the person prompted.
    pub sessions: i64,
    /// Days with a prompt.
    pub active_days: i64,
    /// Worktree directories whose first session started in the span.
    pub worktrees: i64,
}

impl Totals {
    /// Agent time per hour of the person's, once both are known.
    pub fn leverage(&self) -> Option<f64> {
        (self.active_ms > 0 && self.agent_ms > 0)
            .then(|| self.agent_ms as f64 / self.active_ms as f64)
    }
}

/// One local day.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct Day {
    /// Unix milliseconds of its local midnight.
    pub at: i64,
    pub prompts: i64,
    pub active_ms: i64,
    pub agent_ms: i64,
}

/// Averages per day over the days since the person's history began: the
/// first local day the index holds a prompt for, or the span's first day
/// when history is older. Days before someone started, such as before they
/// installed Sheprd, never pull an average down.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct Daily {
    /// Days counted, today included; zero without any history.
    pub days: i64,
    /// The person's estimated time a day.
    pub active_ms: i64,
    /// The agents' estimated time a day.
    pub agent_ms: i64,
}

impl Daily {
    fn of(summary: &Summary) -> Self {
        let Some(first) = summary.history_since else {
            return Self::default();
        };
        let start = summary
            .days
            .iter()
            .position(|day| day.at + DAY > first)
            .unwrap_or(summary.days.len());
        let days = i64::try_from(summary.days.len() - start).unwrap_or(0);
        if days == 0 {
            return Self::default();
        }
        Self {
            days,
            active_ms: summary.totals.active_ms / days,
            agent_ms: summary.totals.agent_ms / days,
        }
    }
}

/// A label and how much of the span it took.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Share {
    pub label: String,
    pub count: i64,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct Streak {
    /// Days in a row with a prompt, ending today, or yesterday while
    /// today has none yet.
    pub current: u32,
    /// The longest run within the span.
    pub longest: u32,
}

/// What the You page shows. Plain data, serialized as is for the command
/// line.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct Summary {
    pub range: Range,
    pub since: i64,
    pub until: i64,
    /// The offset from UTC the days were cut at, in milliseconds: a day's
    /// date is the UTC date of `at + offset`, whatever zone the reader is
    /// in now, so daylight-saving changes never move a day.
    #[serde(default)]
    pub offset: i64,
    /// The oldest prompt the index holds, on any machine.
    pub history_since: Option<i64>,
    pub totals: Totals,
    pub previous: Totals,
    /// One per local day, oldest first.
    pub days: Vec<Day>,
    /// Prompts by local hour, midnight first.
    pub hours: Vec<i64>,
    pub median_words: i64,
    pub streak: Streak,
    /// Averages per day since history began; older summaries carry none.
    #[serde(default)]
    pub daily: Daily,
    /// Prompts by the device Sheprd's note named; `other` without one.
    pub devices: Vec<Share>,
    /// Prompts by agent and by the session's model.
    pub agents: Vec<Share>,
    pub models: Vec<Share>,
    /// Agent milliseconds by project.
    pub projects: Vec<Share>,
    /// What the app counted itself; filled by whoever read [`counts`].
    pub app: counts::Totals,
}

impl Summary {
    /// A span with nothing in it yet: every day, every hour, all zero.
    pub fn empty(query: &Query) -> Self {
        Self {
            range: query.range,
            since: query.since,
            until: query.until,
            offset: query.offset,
            hours: vec![0; 24],
            days: (0..query.range.days())
                .map(|index| Day {
                    at: query.since + index * DAY,
                    ..Day::default()
                })
                .collect(),
            ..Self::default()
        }
    }
}

/// One indexed block of a user message, with its session's fields. A
/// message's blocks share their session and time.
#[derive(Clone, Debug)]
pub(crate) struct PromptRow {
    pub at: i64,
    pub seq: i64,
    pub session: String,
    pub agent: String,
    pub model: Option<String>,
    pub text: String,
}

/// Agent work in one quarter hour of one directory.
#[derive(Clone, Debug)]
pub(crate) struct WorkRow {
    pub quarter: i64,
    pub cwd: Option<String>,
    pub ms: i64,
}

/// The worktree a working directory is in: the path through the directory
/// after `worktrees/<repo>/`, or `None` outside one.
pub fn worktree(cwd: &str) -> Option<&str> {
    const SEPARATORS: [char; 2] = ['/', '\\'];
    let (mut inside, mut after, mut end) = (false, 0, 0);
    for part in cwd.split_inclusive(SEPARATORS) {
        end += part.len();
        let name = part.trim_end_matches(SEPARATORS);
        if name.is_empty() {
            continue;
        }
        if inside {
            after += 1;
            if after == 2 {
                return Some(cwd[..end].trim_end_matches(SEPARATORS));
            }
        } else if name == "worktrees" {
            inside = true;
        }
    }
    None
}

/// What the store read for one span.
#[derive(Default)]
pub(crate) struct Span {
    pub prompts: Vec<PromptRow>,
    pub work: Vec<WorkRow>,
    pub worktrees: i64,
}

/// Folds `current` and `previous` into a summary.
pub(crate) fn fold(
    query: &Query,
    current: &Span,
    previous: &Span,
    history_since: Option<i64>,
) -> Summary {
    let mut summary = Summary {
        history_since,
        ..Summary::empty(query)
    };
    summary.previous = totals(&query.previous(), previous, &mut None);
    let mut detail = Some(Detail::default());
    summary.totals = totals(query, current, &mut detail);
    let Some(detail) = detail else {
        return summary;
    };
    for (index, day) in detail.days.into_iter().enumerate() {
        if let Some(slot) = summary.days.get_mut(index) {
            slot.prompts = day.prompts;
            slot.active_ms = day.active_ms;
            slot.agent_ms = day.agent_ms;
        }
    }
    summary.hours = detail.hours;
    let mut words = detail.words;
    words.sort_unstable();
    summary.median_words = words.get(words.len() / 2).copied().unwrap_or(0);
    summary.streak = streak(&summary.days);
    summary.daily = Daily::of(&summary);
    summary.devices = ranked(detail.devices);
    summary.agents = ranked(detail.agents);
    summary.models = ranked(detail.models);
    summary.projects = ranked(detail.projects);
    summary
}

/// What only the current span needs beyond its totals.
#[derive(Default)]
struct Detail {
    days: Vec<Day>,
    hours: Vec<i64>,
    words: Vec<i64>,
    devices: HashMap<String, i64>,
    agents: HashMap<String, i64>,
    models: HashMap<String, i64>,
    projects: HashMap<String, i64>,
}

fn totals(query: &Query, span: &Span, detail: &mut Option<Detail>) -> Totals {
    let days = usize::try_from(query.range.days()).unwrap_or(0);
    if let Some(detail) = detail {
        detail.days = vec![Day::default(); days];
        detail.hours = vec![0; 24];
    }
    let mut totals = Totals {
        worktrees: span.worktrees,
        ..Totals::default()
    };
    let mut rows: Vec<&PromptRow> = span.prompts.iter().collect();
    rows.sort_by(|a, b| (a.at, &a.session, a.seq).cmp(&(b.at, &b.session, b.seq)));
    let mut sessions = std::collections::HashSet::new();
    let mut active_days = vec![false; days];
    let mut last = None;
    for message in rows.chunk_by(|a, b| a.at == b.at && a.session == b.session) {
        let Some(row) = message.first() else {
            continue;
        };
        let Some(prompt) = prompt(message.iter().map(|row| row.text.as_str())) else {
            continue;
        };
        let Some(day) = query.day(row.at) else {
            continue;
        };
        let active = last.map_or(ACTIVE_CAP, |last: i64| (row.at - last).clamp(0, ACTIVE_CAP));
        last = Some(row.at);
        let words = i64::try_from(prompt.words).unwrap_or(i64::MAX);
        totals.prompts += 1;
        totals.phone_prompts += i64::from(prompt.from_phone());
        totals.image_prompts += i64::from(prompt.image);
        totals.words = totals.words.saturating_add(words);
        totals.active_ms += active;
        sessions.insert(row.session.as_str());
        if let Some(seen) = active_days.get_mut(day) {
            *seen = true;
        }
        let Some(detail) = detail else {
            continue;
        };
        if let Some(slot) = detail.days.get_mut(day) {
            slot.prompts += 1;
            slot.active_ms += active;
        }
        if let Some(hour) = detail.hours.get_mut(query.hour(row.at)) {
            *hour += 1;
        }
        if words > 0 {
            detail.words.push(words);
        }
        *detail
            .devices
            .entry(prompt.device.unwrap_or("other").to_owned())
            .or_default() += 1;
        *detail.agents.entry(row.agent.clone()).or_default() += 1;
        if let Some(model) = &row.model {
            *detail.models.entry(model.clone()).or_default() += 1;
        }
    }
    totals.sessions = i64::try_from(sessions.len()).unwrap_or(i64::MAX);
    totals.active_days = active_days.iter().filter(|seen| **seen).count() as i64;
    for row in &span.work {
        let Some(day) = query.day(row.quarter.max(query.since)) else {
            continue;
        };
        totals.agent_ms += row.ms;
        let Some(detail) = detail else {
            continue;
        };
        if let Some(slot) = detail.days.get_mut(day) {
            slot.agent_ms += row.ms;
        }
        let label = row.cwd.as_deref().map(project).unwrap_or_default();
        if !label.is_empty() {
            *detail.projects.entry(label).or_default() += row.ms;
        }
    }
    totals
}

fn streak(days: &[Day]) -> Streak {
    let mut streak = Streak::default();
    let mut run = 0;
    for day in days {
        run = if day.prompts > 0 { run + 1 } else { 0 };
        streak.longest = streak.longest.max(run);
    }
    let mut recent = days.iter().rev().peekable();
    if recent.peek().is_some_and(|today| today.prompts == 0) {
        recent.next();
    }
    streak.current = recent.take_while(|day| day.prompts > 0).count() as u32;
    streak
}

fn ranked(counts: HashMap<String, i64>) -> Vec<Share> {
    let mut shares: Vec<Share> = counts
        .into_iter()
        .map(|(label, count)| Share { label, count })
        .collect();
    shares.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.label.cmp(&b.label)));
    shares.truncate(MAX_SHARES);
    shares
}

#[cfg(test)]
mod tests;
