//! What a daemon-spawned terminal runs when a phone or web client opens a
//! workspace that is not a chat: a terminal agent, a T3 endpoint, or nothing
//! for a shell (which the daemon starts on its own).
//!
//! Kept beside `hub/sheprd.rs` because it is that backend's spawn policy: the
//! argv, environment and pane labels every `spawn_terminal` call carries.

use std::collections::BTreeMap;

use sheprd_chat_protocol::{ENDPOINT_ENV, EndpointId, TOKEN};

use crate::hub::{Error, Result, new_workspace::Landing};

#[derive(Default)]
pub(super) struct LandingSpawn {
    pub argv: Vec<String>,
    pub env: Vec<(String, String)>,
    pub labels: BTreeMap<String, String>,
}

/// The argv, environment and pane labels a [`Landing`] spawns with.
pub(super) fn spawn_args(landing: &Landing) -> Result<LandingSpawn> {
    match landing {
        Landing::Agent(kind, pi_program) => {
            let env = kind.spawn_env(*pi_program);
            Ok(LandingSpawn {
                argv: kind.start_argv_for(*pi_program, None),
                env,
                ..Default::default()
            })
        }
        Landing::T3 { .. } => {
            let endpoint = EndpointId::random().to_string();
            let argv = landing
                .chat_argv(&endpoint)
                .ok_or(Error::BackendUnavailable(
                    sheprd_backend::WorktreeBackend::T3,
                ))?;
            let mut labels = BTreeMap::new();
            labels.insert(TOKEN.to_owned(), endpoint.clone());
            Ok(LandingSpawn {
                argv,
                env: vec![(ENDPOINT_ENV.to_owned(), endpoint)],
                labels,
            })
        }
        Landing::Shell | Landing::Chat(_, _) => Ok(LandingSpawn::default()),
    }
}
