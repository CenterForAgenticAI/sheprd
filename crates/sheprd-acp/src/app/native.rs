//! Launching natively reached built-in agents (Claude, Codex, Pi) with their
//! MCP servers and reading their saved session logs.

use std::{ffi::OsString, path::Path};

use crate::{agents::Agent, harness::Reach};

/// What starting a natively reached agent needs.
pub(super) struct Native {
    pub(super) args: Vec<OsString>,
    pub(super) env: Vec<(&'static str, String)>,
    pub(super) given: bool,
    pub(super) reach: Box<dyn Reach>,
}

/// The arguments and environment that start `agent`'s own program, and the
/// translator that reaches it, continuing session `load` when set; `given` is
/// `true` when they pass `servers` to it.
pub(super) fn native(agent: Agent, load: Option<&str>, servers: &[crate::mcp::Server]) -> Native {
    let given = !servers.is_empty();
    match agent {
        Agent::Codex => {
            let mut args: Vec<OsString> = crate::mcp::codex_overrides(servers)
                .into_iter()
                .map(Into::into)
                .collect();
            args.extend(crate::codex::args());
            Native {
                args,
                env: Vec::new(),
                given,
                reach: crate::codex::reach(),
            }
        }
        Agent::Pi => {
            let (args, env, given) = crate::pi::launch(load, servers);
            Native {
                args,
                env,
                given,
                reach: crate::pi::reach(),
            }
        }
        // `launch` reaches no other agent natively; Claude is the default.
        _ => {
            let session = load.map_or_else(|| uuid::Uuid::new_v4().to_string(), str::to_owned);
            let mut args = crate::claude::args(&session, load.is_some());
            if given {
                let config = crate::mcp::claude_config(servers);
                args.extend(["--mcp-config".into(), config.into()]);
            }
            Native {
                args,
                env: Vec::new(),
                given,
                reach: crate::claude::reach(session),
            }
        }
    }
}

/// What a natively reached agent's log says of session `load`, for an agent
/// whose log this program can read.
pub(super) fn native_history(
    agent: Agent,
    load: Option<&str>,
    cwd: &Path,
) -> Option<crate::history::Result<sheprd_chat_protocol::Transcript>> {
    let agent = crate::mirror::transcript::TranscriptAgent::try_from(agent).ok()?;
    Some(crate::history::load(agent, load?, cwd))
}
