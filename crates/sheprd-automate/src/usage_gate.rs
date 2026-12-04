//! The `usage_check` step: reads an AI provider's plan usage on this host,
//! as Sheprd's status bar does, and judges whether its limit windows will
//! have room left at their reset if use keeps the rate it had so far.
//!
//! The daemon reads only what needs no permission, so macOS never asks from
//! a background process; a provider it cannot read fails the check, as
//! unknown room is never taken for spare room. Answers are kept a few
//! minutes, so a script firing every minute does not ask the service each
//! time.

use crate::steps::{Error, Outcome, StepResult, note};
use sheprd_automation::UsageWindow;
use sheprd_usage::{
    UsageConfig,
    model::{Kind, Report, Window, countdown},
    registry,
};
use std::{
    collections::HashMap,
    path::Path,
    sync::{Mutex, PoisonError},
    time::{Duration, Instant, SystemTime},
};

/// How long an answer is reused. The services rate limit these endpoints
/// and the numbers move slowly.
const FRESH: Duration = Duration::from_secs(5 * 60);

/// The last answer for each provider, and when it came.
static ANSWERS: Mutex<Option<HashMap<&'static str, (Instant, Report)>>> = Mutex::new(None);

/// Reads `provider`'s usage, or the answer kept from a few minutes ago, and
/// judges it.
pub fn execute(
    log: &Path,
    provider: &str,
    window: UsageWindow,
    spare: u32,
    max_used: Option<u32>,
) -> Outcome {
    let found = registry::find(provider).ok_or_else(|| Error::UnknownUsageProvider {
        provider: provider.to_owned(),
    })?;
    let report = report(found)?;
    let (ok, lines) = judge(&report, window, spare, max_used, SystemTime::now());
    for line in &lines {
        note(log, line);
    }
    let verdict = if ok { "passes" } else { "fails" };
    let line = format!("{}: {verdict}", lines.join("; "));
    note(log, &format!("usage_check {provider} {verdict}"));
    Ok(StepResult {
        ok,
        log_tail: line,
        ..StepResult::default()
    })
}

fn report(provider: sheprd_usage::Provider) -> Result<Report, Error> {
    let now = Instant::now();
    {
        let answers = ANSWERS.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((at, report)) = answers.as_ref().and_then(|map| map.get(provider.id()))
            && now.duration_since(*at) < FRESH
        {
            return Ok(report.clone());
        }
    }
    let report = sheprd_usage::read_quietly(provider, &UsageConfig::default())
        .ok_or_else(|| Error::UsageNotSignedIn {
            provider: provider.name().to_owned(),
        })?
        .map_err(|source| Error::Usage {
            provider: provider.name().to_owned(),
            source,
        })?;
    ANSWERS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get_or_insert_with(HashMap::new)
        .insert(provider.id(), (now, report.clone()));
    Ok(report)
}

/// Whether every window `window` names passes, and a line for each. A
/// window passes when at least `spare` percent of it is left over at its
/// reset at the rate used so far, and no more than `max_used` is used
/// already. Too early in a window to judge its rate, what is used so far
/// stands in for the projection. A window past its reset says nothing of
/// the one that began since, and no window at all fails.
pub(crate) fn judge(
    report: &Report,
    window: UsageWindow,
    spare: u32,
    max_used: Option<u32>,
    now: SystemTime,
) -> (bool, Vec<String>) {
    let windows = report
        .windows
        .iter()
        .filter(|found| found.resets_at.is_none_or(|at| at > now))
        .filter(|found| matches(window, &found.kind))
        .collect::<Vec<_>>();
    if windows.is_empty() {
        return (
            false,
            vec![format!(
                "{} reports no {} limit",
                report.provider.name(),
                match window {
                    UsageWindow::All => "current",
                    other => other.name(),
                }
            )],
        );
    }
    let mut ok = true;
    let lines = windows
        .into_iter()
        .map(|found| {
            let (passes, line) = one(found, spare, max_used, now);
            ok &= passes;
            format!("{} {}", report.provider.name(), line)
        })
        .collect();
    (ok, lines)
}

fn matches(window: UsageWindow, kind: &Kind) -> bool {
    match window {
        UsageWindow::All => true,
        UsageWindow::Daily => *kind == Kind::Daily,
        UsageWindow::Monthly => *kind == Kind::Monthly,
        UsageWindow::Session => *kind == Kind::Session,
        UsageWindow::Weekly => *kind == Kind::Weekly,
    }
}

fn one(window: &Window, spare: u32, max_used: Option<u32>, now: SystemTime) -> (bool, String) {
    let projected = window.projected(now);
    let at_reset = projected.unwrap_or(window.used);
    let left = 100. - at_reset;
    let mut passes = left >= spare as f32;
    let mut line = format!("{}: {}% used", window.kind.title(), window.percent());
    match projected {
        Some(projected) => line.push_str(&format!(", on pace for {}%", projected.round())),
        None => line.push_str(", too early to judge its pace"),
    }
    if let Some(resets) = window.resets_in(now) {
        line.push_str(&format!(" at its reset in {}", countdown(resets)));
    }
    line.push_str(&format!(" ({}% spare", left.max(0.).round()));
    if spare > 0 {
        line.push_str(&format!(", wants {spare}%"));
    }
    line.push(')');
    if let Some(most) = max_used
        && window.used > most as f32
    {
        passes = false;
        line.push_str(&format!(", over {most}% used"));
    }
    (passes, line)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
