//! The panel every `chat rail run` of one id shares: a row for each check,
//! and one for each test that failed in it. The panel itself is the only
//! record, so a run reads the one that shows and replaces its own rows.

use super::progress::{MAX_FAILURES, Progress};
use sheprd_chat_protocol::{
    RailAction, RailBadge, RailComponent, RailListItem, RailPanel, RailProgress, RailTone,
    rail::{MAX_LABEL_BYTES, RailError},
};
use std::time::Duration;

const CHECKS: &str = "checks";
const FAILURES: &str = "failures";
/// Checks a panel keeps; the oldest finished one makes room.
const MAX_CHECKS: usize = 16;
/// Failed tests a panel lists, of every check together.
const MAX_FAILURE_ROWS: usize = 24;
/// Bytes of a check's name, short enough for a row and an action's prompt.
const MAX_NAME_BYTES: usize = 120;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum State {
    Running,
    Passed,
    Failed,
    /// Ended by a signal, such as the agent's own time limit.
    Stopped,
}

/// One check as it stands.
#[derive(Clone, Debug)]
pub(super) struct Check {
    pub(super) name: String,
    pub(super) state: State,
    pub(super) progress: Progress,
    pub(super) elapsed: Duration,
}

/// `text` on one line without controls, at most `max` bytes; test names and
/// commands are whatever a project printed.
pub(super) fn label(text: &str, max: usize) -> String {
    let mut line = String::new();
    for word in text
        .split(|c: char| c.is_whitespace() || crate::notifications::unsafe_char(c))
        .filter(|word| !word.is_empty())
    {
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
        if line.len() > max {
            break;
        }
    }
    if line.len() > max {
        let end = line.floor_char_boundary(max.saturating_sub('…'.len_utf8()));
        line.truncate(end);
        line.push('…');
    }
    line
}

/// A check's name as its row shows it, which is also how a later run of the
/// same check finds the row.
pub(super) fn name(text: &str) -> String {
    let name = label(text, MAX_NAME_BYTES);
    if name.is_empty() {
        "check".to_owned()
    } else {
        name
    }
}

fn duration(elapsed: Duration) -> String {
    let seconds = elapsed.as_secs();
    match seconds {
        0 => format!("{}ms", elapsed.as_millis()),
        1..60 => format!("{seconds}s"),
        _ => format!("{}m {:02}s", seconds / 60, seconds % 60),
    }
}

impl Check {
    fn row(&self) -> RailListItem {
        let progress = &self.progress;
        let running = self.state == State::Running;
        let (tone, word) = match self.state {
            State::Running => (RailTone::Accent, "running"),
            State::Passed => (RailTone::Success, "passed"),
            State::Failed => (RailTone::Danger, "failed"),
            State::Stopped => (RailTone::Warning, "stopped"),
        };
        let mut facts: Vec<String> = [
            (progress.failed, "failed"),
            (progress.passed, "passed"),
            (progress.skipped, "skipped"),
        ]
        .into_iter()
        .filter(|(count, _)| *count > 0)
        .map(|(count, word)| format!("{count} {word}"))
        .collect();
        if running && let Some(latest) = &progress.latest {
            facts.push(label(latest, MAX_LABEL_BYTES));
        }
        let value = match (running, progress.total) {
            (true, Some(total)) if total > 0 => Some(format!("{}/{total}", progress.done())),
            (true, _) => None,
            (false, _) => Some(duration(self.elapsed)),
        };
        RailListItem {
            title: self.name.clone(),
            subtitle: (!facts.is_empty()).then(|| facts.join(" · ")),
            dot: tone,
            value,
            spark: running.then(|| progress.share()).flatten(),
            badge: Some(RailBadge {
                text: word.to_owned(),
                tone,
            }),
            action: (self.state == State::Failed).then(|| RailAction::Draft {
                prompt: format!("Fix the failing check `{}`.", self.name), // i18n: data
            }),
            mono: false,
        }
    }

    /// A row for each test that failed, naming the check under it.
    fn failure_rows(&self) -> impl Iterator<Item = RailListItem> {
        self.progress.failures.iter().filter_map(|test| {
            let title = label(test, MAX_LABEL_BYTES);
            (!title.is_empty()).then(|| RailListItem {
                action: Some(RailAction::Draft {
                    prompt: format!("Fix the failing test `{title}` in `{}`.", self.name), // i18n: data
                }),
                title,
                subtitle: Some(self.name.clone()),
                dot: RailTone::Danger,
                value: None,
                spark: None,
                badge: None,
                mono: true,
            })
        })
    }
}

/// The rows of `panel`'s list called `list`.
fn rows(panel: Option<&RailPanel>, list: &str) -> Vec<RailListItem> {
    panel
        .into_iter()
        .flat_map(|panel| &panel.body)
        .find_map(|component| match component {
            RailComponent::List { id, items } if id.as_deref() == Some(list) => Some(items.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

fn is_running(row: &RailListItem) -> bool {
    row.dot == RailTone::Accent
}

/// `shown`, the panel called `id` now, with `check` in it.
pub(super) fn with_check(
    shown: Option<&RailPanel>,
    id: &str,
    title: &str,
    check: &Check,
) -> RailPanel {
    let mut checks = rows(shown, CHECKS);
    let mut failures = rows(shown, FAILURES);
    match checks.iter_mut().find(|row| row.title == check.name) {
        Some(row) => *row = check.row(),
        None => {
            if checks.len() >= MAX_CHECKS {
                let oldest = checks.iter().position(|row| !is_running(row)).unwrap_or(0);
                let gone = checks.remove(oldest);
                failures.retain(|row| row.subtitle.as_ref() != Some(&gone.title));
            }
            checks.push(check.row());
        }
    }
    failures.retain(|row| row.subtitle.as_ref() != Some(&check.name));
    // This run's own go first, so another check's many never hide them.
    failures.splice(0..0, check.failure_rows().take(MAX_FAILURES));
    failures.truncate(MAX_FAILURE_ROWS);

    let (badge, progress) = summary(&checks);
    let mut panel = RailPanel {
        id: id.to_owned(),
        title: title.to_owned(),
        icon: None,
        badge: Some(badge),
        pinned: shown.is_some_and(|panel| panel.pinned),
        below_header: Some(progress),
        body: body(&checks, &failures),
    };
    // Names that escape to many bytes: the checks matter more.
    while !failures.is_empty() && panel.validate() == Err(RailError::TooLarge) {
        failures.pop();
        panel.body = body(&checks, &failures);
    }
    panel
}

fn body(checks: &[RailListItem], failures: &[RailListItem]) -> Vec<RailComponent> {
    let list = |id: &str, items: &[RailListItem]| RailComponent::List {
        id: Some(id.to_owned()),
        items: items.to_vec(),
    };
    let mut body = vec![list(CHECKS, checks)];
    if !failures.is_empty() {
        body.push(RailComponent::Divider);
        body.push(list(FAILURES, failures));
    }
    body
}

/// The header's badge and bar, which show while the panel is folded too.
fn summary(checks: &[RailListItem]) -> (RailBadge, RailProgress) {
    let count = |tone| checks.iter().filter(|row| row.dot == tone).count();
    let running = count(RailTone::Accent);
    let failed = count(RailTone::Danger);
    let stopped = count(RailTone::Warning);
    let (text, tone) = if failed > 0 {
        (format!("{failed} failed"), RailTone::Danger)
    } else if running > 0 {
        (
            format!("{}/{}", checks.len() - running, checks.len()),
            RailTone::Accent,
        )
    } else if stopped > 0 {
        (format!("{stopped} stopped"), RailTone::Warning)
    } else {
        ("passed".to_owned(), RailTone::Success)
    };
    // Each check is as long as the next: nothing says how long they take.
    let value = checks
        .iter()
        .map(|row| {
            if is_running(row) {
                u64::from(row.spark.unwrap_or(0))
            } else {
                100
            }
        })
        .sum();
    let progress = RailProgress {
        value: Some(value),
        max: (checks.len() as u64).max(1) * 100,
        tone,
        // Nothing to measure yet: one check, and no word of how far it is.
        indeterminate: running > 0 && value == 0,
        ..RailProgress::default()
    };
    (RailBadge { text, tone }, progress)
}
