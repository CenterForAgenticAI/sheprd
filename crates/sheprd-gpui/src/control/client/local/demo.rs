//! `sheprd demo`: answered here from the demo profiles, whether or not the
//! person's own Sheprd runs. Stopping or driving a demo asks it through its
//! own control socket, never the person's.

use super::super::Output;
use crate::{cli::control::DemoCommand, demo};
use serde::Serialize;
use sheprd_control_protocol::protocol::demo::{DemoOp, Reply};
use std::io::{BufRead, Seek, SeekFrom, Write};

#[derive(Serialize)]
struct Shown {
    profile: String,
    preset: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    scenario: Option<String>,
    clock: &'static str,
    bare: bool,
    /// How a phone reaches it, when it shows on phones.
    #[serde(skip_serializing_if = "Option::is_none")]
    phone: Option<demo::phone::Reach>,
    #[serde(skip_serializing_if = "Option::is_none")]
    phone_port: Option<u16>,
    running: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pid: Option<u32>,
    journal: String,
    entries: usize,
}

fn shown(profile: &demo::Profile) -> Shown {
    let opts = profile.options();
    Shown {
        profile: profile.root().display().to_string(),
        preset: opts.preset.name(),
        scenario: opts.scenario,
        clock: opts.clock.name(),
        bare: opts.bare,
        phone: profile.phone(),
        phone_port: profile.phone_port(),
        running: profile.running(),
        pid: profile.pid(),
        journal: profile.journal().display().to_string(),
        entries: profile.journal_entries(),
    }
}

pub(in crate::control::client) fn demo(command: DemoCommand) -> crate::Result<Output> {
    let home = demo::home()?;
    match command {
        DemoCommand::Start {
            options,
            phone,
            profile,
        } => started(&demo::launch_with(&home, &options, phone, profile)?),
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
            let stopped: Vec<String> = stop_profiles(&home)?
                .into_iter()
                .map(|profile| profile.root().display().to_string())
                .collect();
            Output::data(
                // i18n: data
                format!("Asked {} demo(s) to quit", stopped.len()),
                &stopped,
            )
        }
        DemoCommand::Reset {
            overrides,
            phone,
            profile,
        } => {
            let target = profile
                .as_ref()
                .map(|dir| {
                    demo::resolve_explicit_profile(&home, dir.clone()).map(demo::Profile::new)
                })
                .transpose()?;
            let newest = demo::profiles(&home).into_iter().next();
            let base = target
                .as_ref()
                .filter(|p| p.root().is_dir())
                .or(newest.as_ref());
            let mut opts = base.map(demo::Profile::options).unwrap_or_default();
            overrides.apply(&mut opts);
            let phone = phone.or_else(|| base.and_then(demo::Profile::phone));
            // Nothing running is fine: reset then just starts one.
            let mut stopped = match stop_profiles(&home) {
                Ok(profiles) => profiles,
                Err(crate::Error::Demo(demo::Error::NotRunning)) => Vec::new(),
                Err(error) => return Err(error),
            };
            // An explicit external profile might not be listed under `home` yet;
            // ask it to quit too if it is running.
            if let Some(ref target_profile) = target
                && !stopped.iter().any(|p| p.root() == target_profile.root())
                && target_profile.running()
            {
                target_profile.quit()?;
                stopped.push(target_profile.clone());
            }
            // Wait for the old demo app(s) to close their control socket before
            // relaunching (especially when resetting into the same `--profile`,
            // since `AppOp::Quit` replies before its brief shutdown delay).
            for old in &stopped {
                let _ = old.wait_until_stopped(STOP_WAIT);
            }
            started(&demo::launch_with(&home, &opts, phone, profile)?)
        }
        DemoCommand::Journal {
            lines,
            follow,
            kind,
        } => journal(&home, lines, follow, kind),
        DemoCommand::Pair { target } => pair(&home, target),
        DemoCommand::Tick { steps } => {
            let profile = running_profile(&home)?;
            let Reply::Ticked { steps, ticks } = profile.call_demo(DemoOp::Tick { steps })? else {
                return Err(demo::Error::NotRunning.into());
            };
            Output::data(
                // i18n: data
                format!("Advanced demo by {steps} tick(s) (total {ticks})"),
                &serde_json::json!({ "steps": steps, "ticks": ticks }),
            )
        }
        DemoCommand::Set { agent, state } => {
            let profile = running_profile(&home)?;
            let Reply::AgentSet {
                agent,
                state,
                matched,
            } = profile.call_demo(DemoOp::Set {
                agent,
                state: state.name().to_owned(),
            })?
            else {
                return Err(demo::Error::NotRunning.into());
            };
            Output::data(
                // i18n: data
                format!("Set {matched} agent(s) matching {agent} to {state}"),
                &serde_json::json!({ "agent": agent, "state": state, "matched": matched }),
            )
        }
        DemoCommand::Stats => {
            let profile = running_profile(&home)?;
            let Reply::Stats(stats) = profile.call_demo(DemoOp::Stats)? else {
                return Err(demo::Error::NotRunning.into());
            };
            let text = format!(
                "preset={} clock={} bare={} seed={} hosts={} terminals={} agents={} chats={} streams={} ticks={} events={} missed={} journal={}",
                stats.preset,
                stats.clock,
                stats.bare,
                stats.seed,
                stats.hosts,
                stats.terminals,
                stats.agents,
                stats.chats,
                stats.streams_in_flight,
                stats.ticks,
                stats.events_sent,
                stats.events_missed,
                stats.journal_entries,
            );
            Output::data(text, &stats)
        }
    }
}

fn running_profile(home: &std::path::Path) -> crate::Result<demo::Profile> {
    demo::profiles(home)
        .into_iter()
        .find(demo::Profile::running)
        .ok_or_else(|| demo::Error::NotRunning.into())
}

fn started(profile: &demo::Profile) -> crate::Result<Output> {
    if profile.phone() == Some(demo::phone::Reach::Network) {
        eprintln!("{}", demo::phone::LAN_WARNING);
    }
    Output::data(
        // i18n: data
        format!("Started a demo in {}", profile.root().display()),
        &shown(profile),
    )
}

/// How long `sheprd demo reset` waits for a quitting demo app to close its
/// control socket before relaunching into the same profile.
const STOP_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

/// Asks every running demo to quit; returns the profiles asked. A phone daemon a
/// demo left behind, its app gone, is asked to stop too.
fn stop_profiles(home: &std::path::Path) -> crate::Result<Vec<demo::Profile>> {
    let (running, gone): (Vec<_>, Vec<_>) = demo::profiles(home)
        .into_iter()
        .partition(demo::Profile::running);
    for profile in &gone {
        profile.stop_phone();
    }
    if running.is_empty() {
        return Err(demo::Error::NotRunning.into());
    }
    for profile in &running {
        profile.quit()?;
    }
    Ok(running)
}

fn format_journal_entry(entry: &serde_json::Value) -> String {
    let field = |name: &str| entry[name].as_str().unwrap_or_default().to_owned();
    format!(
        "{:<16} {:<12} {:<4} {}",
        field("effect"),
        field("host"),
        field("terminal"),
        field("detail")
    )
}

fn matches_kind(entry: &serde_json::Value, kind: Option<sheprd_demo::Effect>) -> bool {
    match kind {
        None => true,
        Some(wanted) => {
            entry["effect"]
                .as_str()
                .and_then(sheprd_demo::Effect::parse)
                == Some(wanted)
        }
    }
}

/// The newest profile's last `lines` journal entries, filtered by optional
/// `kind`, and optionally tailed continuously with `follow`.
fn journal(
    home: &std::path::Path,
    lines: usize,
    follow: bool,
    kind: Option<sheprd_demo::Effect>,
) -> crate::Result<Output> {
    let profile = demo::profiles(home)
        .into_iter()
        .next()
        .ok_or(demo::Error::NotRunning)?;
    let path = profile.journal();
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    let filtered: Vec<serde_json::Value> = text
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .filter(|entry| matches_kind(entry, kind))
        .collect();
    let entries: Vec<serde_json::Value> = filtered[filtered.len().saturating_sub(lines)..].to_vec();
    if follow {
        let mut stdout = std::io::stdout().lock();
        for entry in &entries {
            let _ = writeln!(stdout, "{}", format_journal_entry(entry));
        }
        let _ = stdout.flush();
        let mut pos = text.len() as u64;
        loop {
            std::thread::sleep(std::time::Duration::from_millis(250));
            if let Ok(mut file) = std::fs::File::open(&path) {
                let len = file.metadata().map(|m| m.len()).unwrap_or(0);
                if len > pos && file.seek(SeekFrom::Start(pos)).is_ok() {
                    let mut reader = std::io::BufReader::new(file);
                    let mut line = String::new();
                    while let Ok(read) = reader.read_line(&mut line) {
                        if read == 0 {
                            break;
                        }
                        pos += read as u64;
                        if let Ok(entry) = serde_json::from_str::<serde_json::Value>(&line)
                            && matches_kind(&entry, kind)
                        {
                            let _ = writeln!(stdout, "{}", format_journal_entry(&entry));
                            let _ = stdout.flush();
                        }
                        line.clear();
                    }
                }
            }
            if !profile.running() {
                break;
            }
        }
        return Output::data(String::new(), &entries);
    }
    let shown = entries
        .iter()
        .map(format_journal_entry)
        .collect::<Vec<_>>()
        .join("\n");
    Output::data(shown, &entries)
}

/// Prints a pairing link for the newest running demo that shows on phones
/// as soon as there is one, then approves the phone that claims it.
fn pair(home: &std::path::Path, target: demo::phone::Target) -> crate::Result<Output> {
    let profile = demo::profiles(home)
        .into_iter()
        .find(|profile| profile.phone().is_some() && profile.running())
        .ok_or(demo::Error::NoPhone)?;
    let device = demo::phone::pair(
        &profile,
        target,
        demo::phone::CLAIM_WAIT,
        |link| {
            // The phone needs the link before this command can answer.
            // i18n: data
            eprintln!("Open this pairing link on the phone:\n{link}");
        },
        confirm,
    )?;
    Output::data(
        // i18n: data
        format!("Paired {device} with the demo"),
        &serde_json::json!({ "device": device }),
    )
}

/// Asks in this terminal whether the phone that claimed is the one in hand:
/// its name and the code both screens show. No terminal is no answer.
fn confirm(device: &str, code: &str) -> bool {
    use std::io::{BufRead, IsTerminal, Write};
    if !std::io::stdin().is_terminal() {
        return false;
    }
    // i18n: data
    eprint!("{device} claimed the link with code {code}. Does the phone show this code? [y/N] ");
    let _ = std::io::stderr().flush();
    let mut answer = String::new();
    std::io::stdin().lock().read_line(&mut answer).is_ok()
        && matches!(answer.trim(), "y" | "Y" | "yes")
}
