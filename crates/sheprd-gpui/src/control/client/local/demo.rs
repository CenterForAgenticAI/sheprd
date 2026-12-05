//! `sheprd demo`: answered here from the demo profiles, whether or not the
//! person's own Sheprd runs. Stopping a demo asks it through its own
//! control socket, never the person's.

use super::super::Output;
use crate::{cli::control::DemoCommand, demo};
use serde::Serialize;

#[derive(Serialize)]
struct Shown {
    profile: String,
    preset: &'static str,
    running: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pid: Option<u32>,
    journal: String,
    entries: usize,
}

fn shown(profile: &demo::Profile) -> Shown {
    Shown {
        profile: profile.root().display().to_string(),
        preset: profile.preset().name(),
        running: profile.running(),
        pid: profile.pid(),
        journal: profile.journal().display().to_string(),
        entries: profile.journal_entries(),
    }
}

pub(in crate::control::client) fn demo(command: DemoCommand) -> crate::Result<Output> {
    let home = demo::home()?;
    match command {
        DemoCommand::Start { preset } => started(&demo::launch(&home, preset)?),
        DemoCommand::Status => {
            let all: Vec<Shown> = demo::profiles(&home).iter().map(shown).collect();
            let text = if all.is_empty() {
                // i18n: data
                "No demo profiles; start one with `sheprd demo start`".to_owned()
            } else {
                all.iter()
                    .map(|profile| {
                        let state = if profile.running {
                            "running"
                        } else {
                            "stopped"
                        };
                        format!(
                            "{state:<8} {:<8} {} ({} journal entries)",
                            profile.preset, profile.profile, profile.entries
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            Output::data(text, &all)
        }
        DemoCommand::Stop => {
            let stopped = stop(&home)?;
            Output::data(
                // i18n: data
                format!("Asked {} demo(s) to quit", stopped.len()),
                &stopped,
            )
        }
        DemoCommand::Reset { preset } => {
            let preset = preset
                .or_else(|| demo::profiles(&home).first().map(demo::Profile::preset))
                .unwrap_or_default();
            // Nothing running is fine: reset then just starts one.
            match stop(&home) {
                Ok(_) | Err(crate::Error::Demo(demo::Error::NotRunning)) => {}
                Err(error) => return Err(error),
            }
            started(&demo::launch(&home, preset)?)
        }
        DemoCommand::Journal { lines } => journal(&home, lines),
    }
}

fn started(profile: &demo::Profile) -> crate::Result<Output> {
    Output::data(
        // i18n: data
        format!("Started a demo in {}", profile.root().display()),
        &shown(profile),
    )
}

/// Asks every running demo to quit; the profiles asked.
fn stop(home: &std::path::Path) -> crate::Result<Vec<String>> {
    let running: Vec<_> = demo::profiles(home)
        .into_iter()
        .filter(demo::Profile::running)
        .collect();
    if running.is_empty() {
        return Err(demo::Error::NotRunning.into());
    }
    running
        .iter()
        .map(|profile| {
            profile.quit()?;
            Ok(profile.root().display().to_string())
        })
        .collect()
}

/// The newest profile's last `lines` journal entries, as JSON lines read
/// back into values; unreadable lines are skipped.
fn journal(home: &std::path::Path, lines: usize) -> crate::Result<Output> {
    let profile = demo::profiles(home)
        .into_iter()
        .next()
        .ok_or(demo::Error::NotRunning)?;
    let text = std::fs::read_to_string(profile.journal()).unwrap_or_default();
    let all: Vec<&str> = text.lines().collect();
    let entries: Vec<serde_json::Value> = all[all.len().saturating_sub(lines)..]
        .iter()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect();
    let shown = entries
        .iter()
        .map(|entry| {
            let field = |name: &str| entry[name].as_str().unwrap_or_default().to_owned();
            format!(
                "{:<7} {:<12} {:<4} {}",
                field("effect"),
                field("host"),
                field("terminal"),
                field("detail")
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    Output::data(shown, &entries)
}
