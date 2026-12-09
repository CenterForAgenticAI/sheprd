//! Installed agent inventory offered by `GET /api/v2/new`: runs
//! `sheprd-acp agents --json` (falling back to plain `agents` on older
//! binaries) so mobile and share sheets can offer models, thinking levels,
//! and permission modes before starting a chat.

use serde::{Deserialize, Serialize};
use sheprd_chat_protocol::{
    Agent, AgentInfo, ConfigOption, HostAgents, OptionCategory, OptionKind,
};
use std::{
    io::Read as _,
    process::Stdio,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

/// How long the search for installed agents may run.
const INSTALLED_WAIT: Duration = Duration::from_secs(2);
/// How often that search is checked on.
const INSTALLED_POLL: Duration = Duration::from_millis(10);
/// Upper bound on bytes read from `sheprd-acp agents --json` (enough for every
/// agent's cached model/option catalog while guarding against runaway output).
const MAX_INVENTORY_BYTES: usize = 2 * 1024 * 1024;

/// One selectable value of an agent setting (a model, thinking level, or mode).
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct OptionChoice {
    pub(crate) id: String,
    pub(crate) name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) description: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct AgentChoice {
    /// What a request names it by.
    pub(crate) id: String,
    pub(crate) name: String,
    /// Models this agent last reported on this host.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) models: Vec<OptionChoice>,
    /// The ACP config option id for selecting a model (e.g. `"model"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) model_option: Option<String>,
    /// The last picked or current model choice id on this host.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) default_model: Option<String>,
    /// Thinking / effort levels this agent last reported on this host.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) thought_levels: Vec<OptionChoice>,
    /// The ACP config option id for selecting a thinking level.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) thought_option: Option<String>,
    /// The last picked or current thinking level choice id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) default_thought: Option<String>,
    /// Modes this agent last reported on this host.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) modes: Vec<OptionChoice>,
    /// The ACP config option id for modes when reported as a config option;
    /// `None` when using legacy `SetMode`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) mode_option: Option<String>,
    /// The last picked or current mode id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) default_mode: Option<String>,
}

impl AgentChoice {
    pub(crate) fn from_info(info: &AgentInfo) -> Self {
        let (models, model_option, default_model) = select_option(info, info.model_option());
        let (thought_levels, thought_option, default_thought) =
            select_option(info, info.thought_level_option());
        let mode_opt = info
            .options
            .iter()
            .find(|option| option.category == OptionCategory::Mode);
        let (modes, mode_option, default_mode) = if mode_opt.is_some() {
            select_option(info, mode_opt)
        } else if let Some(legacy) = &info.modes {
            let choices = legacy
                .available
                .iter()
                .map(|mode| OptionChoice {
                    id: mode.id.clone(),
                    name: mode.name.clone(),
                    description: mode.description.clone(),
                })
                .collect();
            let picked = info
                .picked
                .as_ref()
                .and_then(|settings| settings.mode.clone())
                .filter(|id| legacy.available.iter().any(|mode| &mode.id == id))
                .or_else(|| Some(legacy.current.clone()));
            (choices, None, picked)
        } else {
            (Vec::new(), None, None)
        };
        Self {
            id: info.agent.name().to_owned(),
            name: info.agent.display_name().to_owned(),
            models,
            model_option,
            default_model,
            thought_levels,
            thought_option,
            default_thought,
            modes,
            mode_option,
            default_mode,
        }
    }
}

fn select_option(
    info: &AgentInfo,
    option: Option<&ConfigOption>,
) -> (Vec<OptionChoice>, Option<String>, Option<String>) {
    let Some(option) = option else {
        return (Vec::new(), None, None);
    };
    let OptionKind::Select { choices, current } = &option.kind else {
        return (Vec::new(), None, None);
    };
    let listed: Vec<OptionChoice> = choices
        .iter()
        .map(|choice| OptionChoice {
            id: choice.id.clone(),
            name: choice.name.clone(),
            description: choice.description.clone(),
        })
        .collect();
    if listed.is_empty() {
        return (Vec::new(), None, None);
    }
    let default = info
        .picked_choice(&option.id)
        .filter(|id| choices.iter().any(|choice| choice.id == *id))
        .map(str::to_owned)
        .or_else(|| (!current.is_empty()).then(|| current.clone()));
    (listed, Some(option.id.clone()), default)
}

/// What `sheprd-acp agents --json` (or plain `agents`) lists, or `None` when
/// it could not say.
pub(super) async fn installed_inventory(program: Option<&std::path::Path>) -> Option<HostAgents> {
    let program = program?.to_owned();
    tokio::task::spawn_blocking(move || list_inventory(&program, INSTALLED_WAIT))
        .await
        .ok()?
}

/// Runs `sheprd-acp agents --json` with a fallback to plain `agents`.
pub(crate) fn list_inventory(program: &std::path::Path, wait: Duration) -> Option<HostAgents> {
    if let Some(output) = run_acp(program, &["agents", "--json"], wait)
        && let Ok(inventory) = HostAgents::parse(&output)
    {
        return Some(inventory);
    }
    list_agents(program, wait).map(HostAgents::from_agents)
}

/// Runs the search for at most `wait`. One that overruns is killed and
/// reaped here, so repeated form loads cannot pile up children or threads.
pub(crate) fn list_agents(program: &std::path::Path, wait: Duration) -> Option<Vec<Agent>> {
    let output = run_acp(program, &["agents"], wait)?;
    Some(parse_agents(&String::from_utf8_lossy(&output)))
}

fn run_acp(program: &std::path::Path, args: &[&str], wait: Duration) -> Option<Vec<u8>> {
    run_bounded(program, args, wait, MAX_INVENTORY_BYTES)
}

fn run_bounded(
    program: &std::path::Path,
    args: &[&str],
    wait: Duration,
    max_bytes: usize,
) -> Option<Vec<u8>> {
    let mut command = sheprd_client::new_command(program);
    // A user service's `PATH` is bare; the login shell's finds the agents
    // the user's own shell runs, wherever their profile puts them.
    sheprd_client::login_env::apply(&mut command);
    let mut child = command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    let overflowed = Arc::new(AtomicBool::new(false));
    let reader_overflowed = overflowed.clone();
    // Drain stdout while the child runs so large JSON catalogs (> OS pipe buffer)
    // never deadlock waiting for the parent to read.
    let reader = std::thread::spawn(move || -> Option<Vec<u8>> {
        let mut out = Vec::new();
        let mut chunk = [0u8; 8192];
        loop {
            match stdout.read(&mut chunk) {
                Ok(0) => return Some(out),
                Ok(n) => {
                    if out.len().saturating_add(n) > max_bytes {
                        reader_overflowed.store(true, Ordering::Release);
                        return None;
                    }
                    out.extend_from_slice(&chunk[..n]);
                }
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => return None,
            }
        }
    });

    let deadline = Instant::now() + wait;
    let status = loop {
        if overflowed.load(Ordering::Acquire) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = reader.join();
            return None;
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(INSTALLED_POLL),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = reader.join();
                return None;
            }
        }
    };
    let output = reader.join().ok()??;
    status.success().then_some(output)
}

/// One agent name a line; a name this daemon does not know is skipped.
pub(crate) fn parse_agents(listing: &str) -> Vec<Agent> {
    listing
        .lines()
        .filter_map(|line| line.trim().parse().ok())
        .collect()
}

/// The agents to offer: every one when none were found or the search
/// failed, as an agent installed outside the searched folders can still
/// start, and an empty form could start nothing.
#[cfg(test)]
pub(crate) fn offered(installed: Option<Vec<Agent>>) -> Vec<Agent> {
    installed
        .filter(|agents| !agents.is_empty())
        .unwrap_or_else(|| Agent::ALL.to_vec())
}

/// The structured inventory to offer: every agent bare when none were found
/// or the search failed.
pub(crate) fn offered_inventory(installed: Option<HostAgents>) -> HostAgents {
    installed
        .filter(|inventory| !inventory.agents.is_empty())
        .unwrap_or_else(|| HostAgents::from_agents(Agent::ALL.iter().copied()))
}
