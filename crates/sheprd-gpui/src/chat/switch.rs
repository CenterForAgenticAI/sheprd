//! `sheprd chat switch` directly over the caller's chat attach socket
//! (`SHEPRD_CHAT_ENDPOINT`), so an agent inside a `sheprd-acp` chat can
//! inspect and switch its ACP provider or model even when the Sheprd desktop
//! app is not running (such as in a terminal TUI or on an SSH host).

use super::pull_requests::{acked, address, connect, read_snapshot};
use crate::control::protocol::{
    ErrorCode,
    chat::{ModelChoiceInfo, Reply, SwitchAgentInfo, SwitchOptionsInfo},
};
use serde::Deserialize;
use sheprd_chat_protocol::{
    Agent, ClientMessage, Command, CommandId, ConfigOption, OptionCategory, OptionKind,
    OptionValue, Transcript, picks, write_frame,
};
use std::{ffi::OsStr, io::Write, path::Path};

/// Cached settings file written by `sheprd-acp` (`known.rs`), read only for
/// listing another agent's last-seen model choices.
#[derive(Deserialize)]
struct CachedSettings {
    #[serde(default)]
    options: Vec<ConfigOption>,
}

/// Converts a model `ConfigOption` into wire [`ModelChoiceInfo`] rows.
pub(crate) fn model_choices(option: Option<&ConfigOption>) -> Vec<ModelChoiceInfo> {
    let Some(OptionKind::Select { choices, current }) = option.map(|option| &option.kind) else {
        return Vec::new();
    };
    choices
        .iter()
        .map(|choice| ModelChoiceInfo {
            id: choice.id.clone(),
            name: choice.name.clone(),
            group: choice.group.clone(),
            current: &choice.id == current,
        })
        .collect()
}

/// Both the desktop and the direct socket command list and validate against
/// this snapshot. Keep the running agent so its model can still be changed.
pub(crate) fn filter_agents(transcript: &mut Transcript, features: &crate::config::Features) {
    if let Some(harnesses) = &mut transcript.harnesses {
        harnesses.available.retain(|&agent| {
            harnesses.current == Some(agent) || features.chat_agent_enabled(agent)
        });
    }
}

/// Builds a [`Reply::SwitchOptions`] from a live `transcript` and an optional
/// lookup for cached models of other installed agents.
pub(crate) fn options_reply(
    pane_id: String,
    transcript: &Transcript,
    mut cached_models: impl FnMut(Agent) -> Vec<ModelChoiceInfo>,
) -> Reply {
    let model_option = transcript.option(OptionCategory::Model);
    let models = model_choices(model_option);
    let model = model_option.map(ConfigOption::current_name);
    let model_id = model_option.and_then(|option| match &option.kind {
        OptionKind::Select { current, .. } => Some(current.clone()),
        OptionKind::Toggle { .. } => None,
    });
    let current_agent = transcript
        .harnesses
        .as_ref()
        .and_then(|harnesses| harnesses.current);
    let available_agents = transcript
        .harnesses
        .as_ref()
        .map(|harnesses| {
            harnesses
                .available
                .iter()
                .copied()
                .map(|agent| {
                    let is_current = current_agent == Some(agent);
                    let agent_models = if is_current && !models.is_empty() {
                        models.clone()
                    } else {
                        cached_models(agent)
                    };
                    SwitchAgentInfo {
                        name: agent.name().to_owned(),
                        display_name: agent.display_name().to_owned(),
                        current: is_current,
                        models: agent_models,
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    Reply::SwitchOptions(Box::new(SwitchOptionsInfo {
        pane_id,
        agent: transcript.agent.clone(),
        current_agent: current_agent.map(|agent| agent.name().to_owned()),
        model,
        model_id,
        available_agents,
        models,
    }))
}

/// Lists available ACP agents and models, or switches agent and/or model on
/// the chat named by `env_value` (`SHEPRD_CHAT_ENDPOINT`).
pub(crate) fn run(
    env_value: Option<&OsStr>,
    agent: Option<Agent>,
    model: Option<String>,
) -> crate::Result<Reply> {
    let chat = address(env_value)?;
    run_at(&chat, agent, model)
}

/// Runs against an explicit chat endpoint socket path.
pub(crate) fn run_at(
    chat: &Path,
    agent: Option<Agent>,
    model: Option<String>,
) -> crate::Result<Reply> {
    let (mut reader, mut writer) = connect(chat)?;
    let (welcome_pane, mut transcript) = read_snapshot(&mut reader)?;
    if transcript
        .harnesses
        .as_ref()
        .is_some_and(|h| h.available.contains(&Agent::Moltis))
    {
        let features = crate::config::Config::load()
            .map(|config| config.features)
            .unwrap_or_default();
        if let Some(target) = agent
            && !features.chat_agent_enabled(target)
            && transcript.harnesses.as_ref().and_then(|h| h.current) != Some(target)
        {
            return Err(rejected(
                ErrorCode::Unsupported,
                super::StartError::LumenDisabled.to_string(),
            ));
        }
        filter_agents(&mut transcript, &features);
    }
    let pane_id = welcome_pane.unwrap_or_else(|| "current".to_owned());

    if agent.is_none() && model.is_none() {
        let dir = picks::dir();
        return Ok(options_reply(pane_id, &transcript, |other| {
            let Some(dir) = dir.as_deref() else {
                return Vec::new();
            };
            let Some(cached) = picks::read_json::<CachedSettings>(&picks::offered_path(dir, other))
            else {
                return Vec::new();
            };
            let option = cached
                .options
                .iter()
                .find(|option| option.category == OptionCategory::Model);
            model_choices(option)
        }));
    }

    if transcript.read_only {
        return Err(rejected(
            ErrorCode::Unsupported,
            // i18n: data
            "This chat is read-only and cannot switch agents or models",
        ));
    }

    let current = transcript
        .harnesses
        .as_ref()
        .and_then(|harnesses| harnesses.current);

    let id = CommandId::random();
    match (agent, model) {
        (Some(target), model) if Some(target) != current => {
            validate_agent(&transcript, target)?;
            let scheduled = transcript.turn.is_some();
            send_command(
                &mut reader,
                &mut writer,
                id,
                Command::SwitchAgent {
                    agent: target,
                    model: model.clone(),
                    when_idle: true,
                },
            )?;
            Ok(Reply::Switched {
                pane_id,
                agent: target.name().to_owned(),
                model,
                scheduled,
            })
        }
        (agent, Some(requested_model)) => {
            if let Some(target) = agent {
                validate_agent(&transcript, target)?;
            }
            let Some(option) = transcript.option(OptionCategory::Model) else {
                return Err(rejected(
                    ErrorCode::Unsupported,
                    // i18n: data
                    "This chat's current agent exposes no selectable models",
                ));
            };
            let Some(choice) = option.find_choice(&requested_model) else {
                let choices = model_choices(Some(option));
                let available: Vec<&str> =
                    choices.iter().map(|choice| choice.id.as_str()).collect();
                return Err(rejected(
                    ErrorCode::InvalidRequest,
                    format!(
                        // i18n: data
                        "Unknown model `{requested_model}` for {}; available models: {}",
                        transcript.agent,
                        available.join(", ")
                    ),
                ));
            };
            let command = match agent {
                Some(target) => Command::SwitchAgent {
                    agent: target,
                    model: Some(choice.id.clone()),
                    when_idle: true,
                },
                None => Command::SetOption {
                    id: option.id.clone(),
                    value: OptionValue::Choice {
                        id: choice.id.clone(),
                    },
                },
            };
            send_command(&mut reader, &mut writer, id, command)?;
            let agent_name = current
                .map(|agent| agent.name().to_owned())
                .unwrap_or_else(|| transcript.agent.clone());
            Ok(Reply::Switched {
                pane_id,
                agent: agent_name,
                model: Some(choice.name.clone()),
                scheduled: false,
            })
        }
        (Some(target), None) => {
            validate_agent(&transcript, target)?;
            send_command(
                &mut reader,
                &mut writer,
                id,
                Command::SwitchAgent {
                    agent: target,
                    model: None,
                    when_idle: true,
                },
            )?;
            Ok(Reply::Switched {
                pane_id,
                agent: target.name().to_owned(),
                model: transcript
                    .option(OptionCategory::Model)
                    .map(ConfigOption::current_name),
                scheduled: false,
            })
        }
        (None, None) => Ok(options_reply(pane_id, &transcript, |_| Vec::new())),
    }
}

fn validate_agent(transcript: &Transcript, target: Agent) -> crate::Result<()> {
    let Some(harnesses) = &transcript.harnesses else {
        return Err(rejected(
            ErrorCode::Unsupported,
            // i18n: data
            "This chat cannot switch ACP agents",
        ));
    };
    if !harnesses.available.contains(&target) {
        let offered: Vec<&str> = harnesses.available.iter().map(|a| a.name()).collect();
        return Err(rejected(
            ErrorCode::Unsupported,
            format!(
                // i18n: data
                "Agent `{}` is not installed where this chat runs; available agents: {}",
                target.name(),
                offered.join(", ")
            ),
        ));
    }
    Ok(())
}

fn send_command(
    reader: &mut impl std::io::Read,
    writer: &mut impl Write,
    id: CommandId,
    command: Command,
) -> crate::Result<()> {
    let frame = ClientMessage::Command { command, id };
    write_frame(writer, &frame).map_err(super::pull_requests::Error::from)?;
    writer.flush().map_err(super::pull_requests::Error::from)?;
    acked(reader, id)?;
    Ok(())
}

fn rejected(code: ErrorCode, message: impl Into<String>) -> crate::Error {
    crate::control::Error::Rejected {
        code,
        message: message.into(),
    }
    .into()
}

#[cfg(test)]
mod tests;
