//! Driving Sheprd's tmux server, for hosts whose desktop runs its terminals
//! in tmux. Like herdr-core it keeps no workspaces, so an agent step makes
//! its checkout with Git and starts the agent there in a tmux session of its
//! own, labelled with its run as herdr-core's terminals are.
//!
//! tmux reports nothing about the program a session runs beyond its name, so
//! it cannot say when a terminal agent is ready for a prompt. Only Sheprd
//! chats publish their status into their session, so agents start here as
//! chats, and a terminal-mode agent step is refused rather than typed into
//! blind.

use crate::herdr_core::{RUN_LABEL, SPACE_LABEL};
use sheprd_backend::{AgentStatus, Backend, RunState, Spawn, TerminalId, TerminalInfo};
use sheprd_chat_protocol::{ENDPOINT_ENV, EndpointId, TOKEN};
use std::{collections::BTreeMap, path::Path};

/// Lines of history each automation session keeps, as the app's default.
const SCROLLBACK: usize = 10_000;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Tmux(#[from] sheprd_tmux::Error),
    #[error(
        "tmux cannot tell when a terminal agent is ready for its prompt; run this agent as a chat (mode = \"chat\") or drive herdr-core (terminals = \"herdr-core\")"
    )]
    TerminalAgent,
    #[error("tmux lists no Sheprd chat {0}; only chats can be prompted on tmux")]
    NotChat(String),
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

/// This host's Sheprd tmux server.
#[derive(Clone)]
pub struct TmuxDrive {
    tmux: sheprd_tmux::Tmux,
}

impl std::fmt::Debug for TmuxDrive {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TmuxDrive").finish_non_exhaustive()
    }
}

impl Default for TmuxDrive {
    fn default() -> Self {
        Self::new()
    }
}

impl TmuxDrive {
    pub fn new() -> Self {
        Self {
            tmux: sheprd_tmux::Tmux::new(SCROLLBACK),
        }
    }

    /// Starts a native `sheprd-acp` chat for `harness` in `checkout`, with
    /// `endpoint` and the run's labels set as the session is made, so a
    /// lost reply never leaves an unlabelled agent. Answers its terminal.
    #[allow(clippy::too_many_arguments)]
    pub fn start_chat_in_dir(
        &self,
        checkout: &Path,
        harness: &str,
        agent_args: &[String],
        label: &str,
        space: Option<&str>,
        acp_program: &Path,
        endpoint: &EndpointId,
    ) -> Result<String> {
        let spawn = chat_spawn(
            checkout,
            harness,
            agent_args,
            label,
            space,
            acp_program,
            endpoint,
        );
        Ok(self.tmux.spawn(&spawn)?.id.to_string())
    }

    /// Every session the server keeps, exited ones too.
    pub fn terminals(&self) -> Result<Vec<TerminalInfo>> {
        Ok(self.tmux.terminals()?)
    }

    /// The process tmux started in `terminal`, for sampling its use.
    pub fn root_pid(&self, terminal: &str) -> Option<u32> {
        let id = TerminalId::new(terminal).ok().filter(TerminalId::is_tmux)?;
        self.tmux.root_pid(&id).ok()
    }
}

fn chat_spawn(
    checkout: &Path,
    harness: &str,
    agent_args: &[String],
    label: &str,
    space: Option<&str>,
    acp_program: &Path,
    endpoint: &EndpointId,
) -> Spawn {
    let mut labels = BTreeMap::from([
        (RUN_LABEL.to_owned(), label.to_owned()),
        (TOKEN.to_owned(), endpoint.to_string()),
    ]);
    if let Some(space) = space.filter(|space| !space.is_empty()) {
        labels.insert(SPACE_LABEL.to_owned(), space.to_owned());
    }
    Spawn {
        argv: crate::chat::argv(acp_program, harness, agent_args),
        cwd: Some(checkout.to_path_buf()),
        env: vec![(ENDPOINT_ENV.to_owned(), endpoint.to_string())],
        labels,
        // A name would make the session's ID, and two runs may share one.
        name: None,
    }
}

/// The chat endpoint a tmux session's chat listens on, from its labels.
pub fn endpoint(terminal: &TerminalInfo) -> Option<EndpointId> {
    terminal.labels.get(TOKEN)?.parse().ok()
}

/// The agent a session's chat runs, by the name usage and budgets read
/// (`claude`, not the `Claude` a chat reports), as herdr-core's are named.
pub fn agent(terminal: &TerminalInfo) -> Option<String> {
    sheprd_core_client::agent_name(terminal)
}

/// Whether a session still runs its program.
pub fn live(terminal: &TerminalInfo) -> bool {
    terminal.state == RunState::Running
}

/// Whether a session's chat reports it has nothing to do.
pub fn quiet(terminal: &TerminalInfo) -> bool {
    matches!(terminal.agent, AgentStatus::Idle | AgentStatus::Done)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
