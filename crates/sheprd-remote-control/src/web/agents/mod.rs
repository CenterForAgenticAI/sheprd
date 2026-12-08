//! Remote ACP coding agent inventory, installation, and headless sign-in:
//! - `GET /api/v2/agents`
//! - `POST /api/v2/agents/{agent}/install`
//! - `POST /api/v2/agents/{agent}/auth/start`
//! - `POST /api/v2/agents/{agent}/auth/submit`
//! - `POST /api/v2/agents/{agent}/auth/cancel`

mod error;
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;

pub(crate) use error::Error;

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, PoisonError},
    thread,
    time::{Duration, Instant},
};

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use sheprd_chat_protocol::{
    Agent, AgentInstallStage, AgentInstallStatus, AuthPrompt, AuthState, MAX_AUTH_CODE_BYTES,
    ManagedAgent, ManagedAgentsStatus, StartAgentAuthRequest, SubmitAgentAuthRequest,
};
use sheprd_client::agent_manage::{
    auth::{self, AuthEvent, AuthRunner},
    install, search_path,
};

use super::{ApiError, Device, Shared};

/// Maximum number of agent installs allowed to run concurrently on one host.
const MAX_CONCURRENT_INSTALLS: usize = 2;

/// Abandoned headless login subprocesses are reaped after this long.
const AUTH_SESSION_TTL: Duration = Duration::from_secs(15 * 60);

struct ActiveAuth {
    runner: Option<AuthRunner>,
    prompt: AuthPrompt,
    started: Instant,
}

impl Drop for ActiveAuth {
    fn drop(&mut self) {
        if let Some(mut runner) = self.runner.take() {
            runner.stop();
        }
    }
}

/// Host-side coordinator for agent installation jobs and headless sign-in flows.
#[derive(Default)]
pub(crate) struct Manager {
    installs: Arc<Mutex<HashMap<Agent, AgentInstallStatus>>>,
    auths: Mutex<HashMap<Agent, ActiveAuth>>,
}

impl Manager {
    fn lock_installs(&self) -> std::sync::MutexGuard<'_, HashMap<Agent, AgentInstallStatus>> {
        self.installs.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn lock_auths(&self) -> std::sync::MutexGuard<'_, HashMap<Agent, ActiveAuth>> {
        self.auths.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn poll_auths(&self) {
        let now = Instant::now();
        let mut auths = self.lock_auths();
        let mut finished = Vec::new();
        for (&agent, active) in auths.iter_mut() {
            if now.saturating_duration_since(active.started) >= AUTH_SESSION_TTL {
                finished.push(agent);
                continue;
            }
            let events = active
                .runner
                .as_ref()
                .map(AuthRunner::drain)
                .unwrap_or_default();
            for event in events {
                match event {
                    AuthEvent::Progress {
                        url,
                        user_code,
                        instructions,
                        expects_code,
                    } => {
                        let method_id = active
                            .runner
                            .as_ref()
                            .map(|r| r.method_id.clone())
                            .unwrap_or_default();
                        active.prompt.state = AuthState::InProgress {
                            method_id,
                            url,
                            user_code,
                            instructions,
                            expects_code,
                            code_label: Some("Authorization code".to_owned()),
                        };
                    }
                    AuthEvent::Succeeded => {
                        finished.push(agent);
                    }
                    AuthEvent::Failed(message) => {
                        if let Some(mut runner) = active.runner.take() {
                            runner.stop();
                        }
                        active.prompt.state = AuthState::Failed { message };
                    }
                }
            }
        }
        for agent in finished {
            auths.remove(&agent);
        }
    }

    pub(crate) fn snapshot(&self, installed: &[Agent], demo: bool) -> ManagedAgentsStatus {
        if demo {
            return demo_snapshot();
        }
        self.poll_auths();
        let installs = self.lock_installs();
        let auths = self.lock_auths();
        let agents = Agent::ALL
            .iter()
            .copied()
            .filter(|agent| install::is_installable(*agent) || installed.contains(agent))
            .map(|agent| {
                let is_installed = installed.contains(&agent);
                ManagedAgent {
                    id: agent.name().to_owned(),
                    name: agent.display_name().to_owned(),
                    installed: is_installed,
                    installable: install::is_installable(agent),
                    authenticated: is_installed && auth::is_authenticated(agent),
                    auth_methods: if is_installed {
                        auth::methods_for(agent)
                    } else {
                        Vec::new()
                    },
                    install: installs
                        .get(&agent)
                        .cloned()
                        .unwrap_or_else(AgentInstallStatus::idle),
                    auth: auths.get(&agent).map(|active| active.prompt.clone()),
                }
            })
            .collect();
        ManagedAgentsStatus { agents }
    }

    pub(crate) fn start_install(&self, agent: Agent, demo: bool) -> Result<(), Error> {
        if demo {
            return Err(Error::DemoMode);
        }
        if !install::is_installable(agent) {
            return Err(Error::CannotInstall);
        }
        {
            let mut installs = self.lock_installs();
            if installs
                .get(&agent)
                .is_some_and(|st| st.stage == AgentInstallStage::Installing)
            {
                return Err(Error::AlreadyInstalling);
            }
            let active_count = installs
                .values()
                .filter(|st| st.stage == AgentInstallStage::Installing)
                .count();
            if active_count >= MAX_CONCURRENT_INSTALLS {
                return Err(Error::TooManyInstalls);
            }
            installs.insert(
                agent,
                AgentInstallStatus::installing(format!("Installing {}…", agent.display_name())),
            );
        }

        let installs = Arc::clone(&self.installs);
        let _ = thread::Builder::new()
            .name(format!("agent-install-{}", agent.name()))
            .spawn(move || {
                let step_store = Arc::clone(&installs);
                let result = install::install_agent_local(agent, move |step| {
                    let mut guard = step_store.lock().unwrap_or_else(PoisonError::into_inner);
                    if guard
                        .get(&agent)
                        .is_some_and(|st| st.stage == AgentInstallStage::Installing)
                    {
                        guard.insert(agent, AgentInstallStatus::installing(step));
                    }
                });
                let mut guard = installs.lock().unwrap_or_else(PoisonError::into_inner);
                match result {
                    Ok(()) => {
                        guard.remove(&agent);
                    }
                    Err(error) => {
                        guard.insert(agent, AgentInstallStatus::failed(error.to_string()));
                    }
                }
            });
        Ok(())
    }

    pub(crate) fn start_auth(
        &self,
        agent: Agent,
        method_id: &str,
        demo: bool,
    ) -> Result<(), Error> {
        if demo {
            return Err(Error::DemoMode);
        }
        let methods = auth::methods_for(agent);
        let chosen = methods
            .iter()
            .find(|m| m.id == method_id)
            .ok_or(Error::UnsupportedMethod)?;

        // Drop any previous runner before spawning a new one.
        self.lock_auths().remove(&agent);

        let now = Instant::now();
        if method_id == "api_key" {
            let prompt = AuthPrompt {
                agent: agent.name().to_owned(),
                agent_name: agent.display_name().to_owned(),
                methods,
                state: AuthState::InProgress {
                    method_id: method_id.to_owned(),
                    url: None,
                    user_code: None,
                    instructions: format!(
                        "Paste your API key for {}. It will be stored securely on this computer.",
                        agent.display_name()
                    ),
                    expects_code: true,
                    code_label: Some("API key".to_owned()),
                },
            };
            self.lock_auths().insert(
                agent,
                ActiveAuth {
                    runner: Some(AuthRunner::api_key(agent)),
                    prompt,
                    started: now,
                },
            );
            return Ok(());
        }

        let home = std::env::home_dir();
        let cwd = home
            .clone()
            .unwrap_or_else(|| std::path::PathBuf::from("/"));
        let path = search_path(std::env::var_os("PATH").as_deref(), home.as_deref());
        let active = match AuthRunner::spawn_cli(agent, method_id, &cwd, Some(&path)) {
            Ok(runner) => ActiveAuth {
                runner: Some(runner),
                prompt: AuthPrompt {
                    agent: agent.name().to_owned(),
                    agent_name: agent.display_name().to_owned(),
                    methods: methods.clone(),
                    state: AuthState::InProgress {
                        method_id: method_id.to_owned(),
                        url: None,
                        user_code: None,
                        instructions: format!("Starting {}…", chosen.name),
                        expects_code: false,
                        code_label: Some("Authorization code".to_owned()),
                    },
                },
                started: now,
            },
            Err(error) => ActiveAuth {
                runner: None,
                prompt: AuthPrompt {
                    agent: agent.name().to_owned(),
                    agent_name: agent.display_name().to_owned(),
                    methods,
                    state: AuthState::Failed {
                        message: error.to_string(),
                    },
                },
                started: now,
            },
        };
        self.lock_auths().insert(agent, active);
        Ok(())
    }

    pub(crate) fn submit_auth(&self, agent: Agent, code: &str, demo: bool) -> Result<(), Error> {
        if demo {
            return Err(Error::DemoMode);
        }
        let cleaned = code.trim();
        if cleaned.is_empty()
            || cleaned.len() > MAX_AUTH_CODE_BYTES
            || cleaned.contains(['\n', '\r'])
        {
            return Err(Error::InvalidCode);
        }
        let mut auths = self.lock_auths();
        let active = auths.get_mut(&agent).ok_or(Error::NoActiveAuth)?;
        let runner = active.runner.as_ref().ok_or(Error::NoActiveAuth)?;
        if runner.method_id == "api_key" {
            match auth::save_api_key(agent, cleaned) {
                Ok(_) => {
                    auths.remove(&agent);
                }
                Err(error) => {
                    active.prompt.state = AuthState::Failed {
                        message: error.to_string(),
                    };
                }
            }
            return Ok(());
        }
        if let Err(error) = runner.send_input(cleaned) {
            active.prompt.state = AuthState::Failed {
                message: error.to_string(),
            };
        }
        Ok(())
    }

    pub(crate) fn cancel_auth(&self, agent: Agent) {
        self.lock_auths().remove(&agent);
    }
}

fn demo_snapshot() -> ManagedAgentsStatus {
    let entry = |agent: Agent, installed: bool, authenticated: bool| ManagedAgent {
        id: agent.name().to_owned(),
        name: agent.display_name().to_owned(),
        installed,
        installable: install::is_installable(agent),
        authenticated,
        auth_methods: if installed {
            auth::methods_for(agent)
        } else {
            Vec::new()
        },
        install: AgentInstallStatus::idle(),
        auth: None,
    };
    ManagedAgentsStatus {
        agents: vec![
            entry(Agent::Claude, true, true),
            entry(Agent::Codex, true, true),
            entry(Agent::Gemini, true, false),
            entry(Agent::Copilot, false, false),
            entry(Agent::Opencode, false, false),
            entry(Agent::Kimi, false, false),
            entry(Agent::Pi, false, false),
        ],
    }
}

fn parse_agent_param(raw: &str) -> Result<Agent, Error> {
    raw.parse().map_err(|_| Error::UnknownAgent)
}

async fn probe_installed(state: &Shared) -> Vec<Agent> {
    if state.demo {
        return Vec::new();
    }
    crate::native::installed_agents(state.hub.program().as_deref())
        .await
        .unwrap_or_default()
}

/// `GET /api/v2/agents`.
pub(super) async fn list(
    State(state): State<Shared>,
    _device: Device,
) -> Json<ManagedAgentsStatus> {
    let installed = probe_installed(&state).await;
    Json(state.agents.snapshot(&installed, state.demo))
}

/// `POST /api/v2/agents/{agent}/install`.
pub(super) async fn start_install(
    State(state): State<Shared>,
    _device: Device,
    Path(raw_agent): Path<String>,
) -> Result<(StatusCode, Json<ManagedAgentsStatus>), ApiError> {
    let agent = parse_agent_param(&raw_agent)?;
    state.agents.start_install(agent, state.demo)?;
    let installed = probe_installed(&state).await;
    Ok((
        StatusCode::ACCEPTED,
        Json(state.agents.snapshot(&installed, state.demo)),
    ))
}

/// `POST /api/v2/agents/{agent}/auth/start`.
pub(super) async fn auth_start(
    State(state): State<Shared>,
    _device: Device,
    Path(raw_agent): Path<String>,
    Json(body): Json<StartAgentAuthRequest>,
) -> Result<Json<ManagedAgentsStatus>, ApiError> {
    let agent = parse_agent_param(&raw_agent)?;
    state
        .agents
        .start_auth(agent, &body.method_id, state.demo)?;
    let installed = probe_installed(&state).await;
    Ok(Json(state.agents.snapshot(&installed, state.demo)))
}

/// `POST /api/v2/agents/{agent}/auth/submit`.
pub(super) async fn auth_submit(
    State(state): State<Shared>,
    _device: Device,
    Path(raw_agent): Path<String>,
    Json(body): Json<SubmitAgentAuthRequest>,
) -> Result<Json<ManagedAgentsStatus>, ApiError> {
    let agent = parse_agent_param(&raw_agent)?;
    state.agents.submit_auth(agent, &body.code, state.demo)?;
    let installed = probe_installed(&state).await;
    Ok(Json(state.agents.snapshot(&installed, state.demo)))
}

/// `POST /api/v2/agents/{agent}/auth/cancel`.
pub(super) async fn auth_cancel(
    State(state): State<Shared>,
    _device: Device,
    Path(raw_agent): Path<String>,
) -> Result<Json<ManagedAgentsStatus>, ApiError> {
    let agent = parse_agent_param(&raw_agent)?;
    state.agents.cancel_auth(agent);
    let installed = probe_installed(&state).await;
    Ok(Json(state.agents.snapshot(&installed, state.demo)))
}
