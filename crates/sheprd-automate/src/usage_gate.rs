//! The `usage_check` step: reads an AI provider's plan usage on this host,
//! as Sheprd's status bar does, and judges whether its limit windows will
//! have room left at their reset if use keeps the rate it had so far.
//!
//! The daemon reads only what needs no permission, so macOS never asks from
//! a background process; a provider it cannot read fails the check, as
//! unknown room is never taken for spare room. Answers are kept a few
//! minutes, so a script firing every minute does not ask the service each
//! time, nor again when a chat with a plan limit just did. A read runs on its own thread, so a stop or the step's timeout ends
//! the step at once; the read finishes on its own and still fills the cache.

use crate::steps::{Error, Outcome, StepResult, note};
use sheprd_automation::UsageWindow;
use sheprd_core_client::agent::Until;
use sheprd_usage::{
    model::{Account, Kind, Report, Section, Window, countdown},
    recent, registry,
};
use std::{
    path::Path,
    sync::mpsc,
    thread,
    time::{Duration, SystemTime},
};

/// How often a waiting read looks for a stop request or the deadline.
const NAP: Duration = Duration::from_millis(250);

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

/// The limits every process here shares, read again once they are old.
fn read(provider: sheprd_usage::Provider) -> Result<Report, Error> {
    let name = || provider.name().to_owned();
    let reading = recent::read(provider).map_err(|error| match error {
        recent::Error::NotSignedIn => Error::UsageNotSignedIn { provider: name() },
        recent::Error::RecentlyFailed => Error::UsageRecentlyFailed { provider: name() },
        recent::Error::Usage(source) => Error::Usage {
            provider: name(),
            source,
        },
    })?;
    Ok(Report::new(
        reading.provider,
        Account::default(),
        reading.windows,
    ))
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
