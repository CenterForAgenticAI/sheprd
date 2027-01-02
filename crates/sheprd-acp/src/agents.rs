//! How `herdr-acp` finds the command that starts an agent; the agents
//! themselves are `sheprd_chat_protocol::Agent`, shared with its clients.

use std::{
    ffi::{OsStr, OsString},
    path::{Path, PathBuf},
};

pub(crate) use sheprd_chat_protocol::{Agent, PiProgram};

use moonkit_agents::Programs;
use moonkit_host::{Environment, Policy, SearchPath};

fn environment(path: Option<&OsStr>, home: Option<&Path>, local: Option<&Path>) -> Environment {
    Environment {
        path: path.map(OsStr::to_owned),
        home: home.map(Path::to_owned),
        local_app_data: local.map(Path::to_owned),
    }
}

pub(crate) fn search_path(path: Option<&OsStr>, home: Option<&Path>) -> OsString {
    search_path_with(path, home, Environment::current().local_app_data.as_deref())
}

fn search_path_with(path: Option<&OsStr>, home: Option<&Path>, local: Option<&Path>) -> OsString {
    environment(path, home, local)
        .search(Policy::SheprdAcp)
        .join()
        .unwrap_or_default()
}

fn exact(path: Option<&OsStr>) -> SearchPath {
    environment(
        path,
        std::env::home_dir().as_deref(),
        Environment::current().local_app_data.as_deref(),
    )
    .exact(Policy::SheprdAcp)
}

/// How an agent is reached.
#[derive(Debug, Eq, PartialEq)]
pub(crate) enum Launch {
    /// Private ACP mode of this executable.
    Worker,
    /// The agent's own program, through a translator of its protocol
    /// ([`crate::claude`], [`crate::codex`], [`crate::pi`]).
    Native(PathBuf),
    /// An ACP server: the program and its arguments.
    Acp(OsString, Vec<OsString>),
}

/// How to start `agent`: the agent itself where `herdr-acp` speaks its own
/// protocol and it is on `path`, unless `adapter` asks for ACP; otherwise
/// [`command`]. `pi_program` picks which pi-family program a Pi chat
/// starts; the other agents ignore it.
pub(crate) fn launch(
    agent: Agent,
    path: Option<&OsStr>,
    adapter: bool,
    pi_program: Option<PiProgram>,
) -> Launch {
    if agent == Agent::Moltis {
        return Launch::Worker;
    }
    let search = exact(path);
    if !adapter && let Some(entry) = agent.entry() {
        let found = if agent == Agent::Pi {
            search.first(crate::pi::programs(pi_program))
        } else {
            search.first(entry.native_programs().iter().copied())
        };
        if let Some(found) = found {
            return Launch::Native(found);
        }
    }
    let (program, args) = command(agent, &search);
    Launch::Acp(program, args)
}

/// The host can withdraw Moltis between launches without removing profiles.
pub(crate) fn require_moltis() -> Result<(), crate::cli::Error> {
    if !cfg!(feature = "moltis") {
        return Err(crate::cli::Error::MoltisDisabled);
    }
    if ["SHEPRD_DISABLE_LUMEN", "SHEPRD_DISABLE_MOLTIS"]
        .iter()
        .any(|key| std::env::var_os(key).as_deref() == Some(OsStr::new("1")))
    {
        return Err(crate::cli::Error::MoltisPaused);
    }
    Ok(())
}

/// Only direct ACP and native programs count. A fetcher alone is insufficient.
pub(crate) fn installed(path: Option<&OsStr>) -> Vec<Agent> {
    let search = exact(path);
    Agent::ALL
        .iter()
        .copied()
        .filter(|agent| {
            if *agent == Agent::Moltis {
                return require_moltis().is_ok();
            }
            matches!(agent.entry().map(|entry| entry.programs()), Some(Programs::Any(names))
            if search.first(names.iter().copied()).is_some())
        })
        .collect()
}

/// Try in order, leaving the last candidate by name for launch diagnostics.
fn command(agent: Agent, search: &SearchPath) -> (OsString, Vec<OsString>) {
    let mut fallback = (agent.name(), &[][..]);
    for &(program, args) in agent.candidates() {
        if let Some(found) = search.resolve(program) {
            return (
                found.into_os_string(),
                args.iter().map(OsString::from).collect(),
            );
        }
        fallback = (program, args);
    }
    (
        fallback.0.into(),
        fallback.1.iter().map(OsString::from).collect(),
    )
}

pub(crate) fn find_program(program: &str, path: Option<&OsStr>) -> Option<PathBuf> {
    environment(path, None, None)
        .exact(Policy::SheprdAcp)
        .find(program)
}

#[cfg(test)]
mod tests;
