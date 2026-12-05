//! The `usage_check` step: reads an AI provider's plan usage on this host,
//! as Sheprd's status bar does, and judges whether its limit windows will
//! have room left at their reset if use keeps the rate it had so far.
//!
//! The daemon reads only what needs no permission, so macOS never asks from
//! a background process; a provider it cannot read fails the check, as
//! unknown room is never taken for spare room. Answers are kept a few
//! minutes, so a script firing every minute does not ask the service each
//! time. A read runs on its own thread, so a stop or the step's timeout ends
//! the step at once; the read finishes on its own and still fills the cache.

use crate::steps::{Error, Outcome, StepResult, note};
use sheprd_automation::UsageWindow;
use sheprd_core_client::agent::Until;
use sheprd_usage::{
    UsageConfig,
    model::{Kind, Report, Section, Window, countdown},
    registry,
};
use std::{
    collections::HashMap,
    path::Path,
    sync::{Mutex, PoisonError, mpsc},
    thread,
    time::{Duration, Instant, SystemTime},
};

/// How long an answer is reused. The services rate limit these endpoints
/// and the numbers move slowly.
const FRESH: Duration = Duration::from_secs(5 * 60);
/// How often a waiting read looks for a stop request or the deadline.
const NAP: Duration = Duration::from_millis(250);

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
    until: Until<'_>,
) -> Outcome {
    let found = registry::find(provider).ok_or_else(|| Error::UnknownUsageProvider {
        provider: provider.to_owned(),
    })?;
    let report = report(found, until)?;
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

fn report(provider: sheprd_usage::Provider, until: Until<'_>) -> Result<Report, Error> {
    {
        let answers = ANSWERS.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((at, report)) = answers.as_ref().and_then(|map| map.get(provider.id()))
            && at.elapsed() < FRESH
        {
            return Ok(report.clone());
        }
    }
    let (sender, answer) = mpsc::channel();
    thread::Builder::new()
        .name("usage-check".into())
        .spawn(move || {
            let _ = sender.send(read(provider));
        })
        .map_err(Error::UsageThread)?;
    loop {
        match until.check() {
            Ok(()) => {}
            Err(sheprd_core_client::Error::Stopped) => return Err(Error::UsageStopped),
            Err(_) => return Err(Error::UsageTimedOut),
        }
        match answer.recv_timeout(NAP) {
            Ok(report) => return report,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                return Err(Error::UsageThread(std::io::Error::other(
                    "the read ended without an answer",
                )));
            }
        }
    }
}

/// Asks the service, keeping a good answer for [`FRESH`].
fn read(provider: sheprd_usage::Provider) -> Result<Report, Error> {
    let now = Instant::now();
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
/// stands in for the projection; a window whose length or reset is not
/// known has no pace to judge and fails. Further limits a provider reports
/// beside its headline windows count too. A window past its reset says
/// nothing of the one that began since, and no window at all fails.
pub(crate) fn judge(
    report: &Report,
    window: UsageWindow,
    spare: u32,
    max_used: Option<u32>,
    now: SystemTime,
) -> (bool, Vec<String>) {
    let further = report.sections.iter().filter_map(|section| match section {
        Section::Limit(window) => Some(window),
        _ => None,
    });
    let windows = report
        .windows
        .iter()
        .chain(further)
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
    let mut line = format!("{}: {}% used", window.kind.title(), window.percent());
    let at_reset = match window.projected(now) {
        Some(projected) => {
            line.push_str(&format!(", on pace for {}%", projected.round()));
            projected
        }
        // A known window that just began: its rate says too little yet.
        None if window.length.is_some() && window.resets_at.is_some() => {
            line.push_str(", too early to judge its pace");
            window.used
        }
        None => {
            line.push_str(", pace unknown: the service gives no length or reset");
            return (false, line);
        }
    };
    let left = 100. - at_reset;
    let mut passes = left >= spare as f32;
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
