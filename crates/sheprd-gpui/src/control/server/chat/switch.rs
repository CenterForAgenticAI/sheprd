//! `chat switch`: inspect or switch a chat pane's ACP agent/provider and/or model.

use super::{callers_pane, in_window, not_found};
use crate::control::protocol::{
    Caller, ErrorCode, Response,
    chat::{ModelChoiceInfo, Reply, valid_model},
};
use gpui::App;
use sheprd_chat_protocol::{Agent, Command, ConfigOption, OptionCategory, OptionValue};

pub(super) fn serve(
    caller: &Caller,
    agent: Option<String>,
    model: Option<String>,
    pane: Option<String>,
    cx: &mut App,
) -> Response {
    let target_agent = match agent {
        None => None,
        Some(name) => match name.to_ascii_lowercase().parse::<Agent>() {
            Ok(agent) => Some(agent),
            Err(_) => {
                return Response::error(
                    ErrorCode::InvalidRequest,
                    format!(
                        "Unknown agent `{name}`; known agents are {}",
                        Agent::names()
                    ),
                );
            }
        },
    };
    let model = match model {
        None => None,
        Some(model) if valid_model(&model) => Some(model.trim().to_owned()),
        Some(_) => {
            return Response::error(
                ErrorCode::InvalidRequest,
                "Give a non-empty model name or id",
            );
        }
    };

    in_window(caller, cx, move |view, window, cx| {
        let pane = pane
            .or_else(|| callers_pane(caller))
            .or_else(|| view.focused_core_chat_key(window, cx))
            .or_else(|| {
                view.live
                    .snapshot
                    .as_ref()
                    .and_then(|snapshot| snapshot.focused_pane_id.clone())
            });
        let Some(pane) = pane else {
            return Response::error(ErrorCode::InvalidRequest, "Name a pane with --pane");
        };
        let Some(chat) = view.chats.pane(&pane).filter(|chat| chat.available()) else {
            return not_found(format!("Pane {pane} has no chat this window can switch"));
        };
        let transcript = chat.session.transcript().clone();

        if target_agent.is_none() && model.is_none() {
            let inventory = view
                .endpoints
                .get(view.selected_endpoint)
                .and_then(|endpoint| {
                    view.chats
                        .agents
                        .inventory_for(&endpoint.id, &endpoint.connection.target)
                });
            let reply = crate::chat::switch::options_reply(pane, &transcript, |other| {
                inventory
                    .and_then(|inv| inv.agents.iter().find(|info| info.agent == other))
                    .map(|info| crate::chat::switch::model_choices(info.model_option()))
                    .unwrap_or_default()
            });
            return Response::Chat { reply };
        }

        if transcript.read_only || chat.target.existing.is_some() {
            return Response::error(
                ErrorCode::Unsupported,
                format!("Chat in {pane} is read-only and cannot switch agents or models"),
            );
        }

        let current = transcript
            .harnesses
            .as_ref()
            .and_then(|harnesses| harnesses.current);

        let validate = |target: Agent| -> Result<(), Response> {
            let Some(harnesses) = &transcript.harnesses else {
                return Err(Response::error(
                    ErrorCode::Unsupported,
                    format!("Chat in {pane} cannot switch ACP agents"),
                ));
            };
            if !harnesses.available.contains(&target) {
                let offered: Vec<&str> = harnesses.available.iter().map(|a| a.name()).collect();
                return Err(Response::error(
                    ErrorCode::Unsupported,
                    format!(
                        "Agent `{}` is not installed where {pane} runs; available agents: {}",
                        target.name(),
                        offered.join(", ")
                    ),
                ));
            }
            Ok(())
        };

        let target = chat.target.clone();
        match (target_agent, model) {
            (Some(next_agent), model) if Some(next_agent) != current => {
                if let Err(response) = validate(next_agent) {
                    return response;
                }
                let scheduled = transcript.turn.is_some();
                let command = Command::SwitchAgent {
                    agent: next_agent,
                    model: model.clone(),
                    when_idle: true,
                };
                if let Err(error) = view.chat_send_checked(&pane, &target, command, cx) {
                    return Response::error(ErrorCode::Failed, error.to_string());
                }
                view.chats.last_started = Some(next_agent);
                Response::Chat {
                    reply: Reply::Switched {
                        pane_id: pane,
                        agent: next_agent.name().to_owned(),
                        model,
                        scheduled,
                    },
                }
            }
            (agent_opt, Some(requested_model)) => {
                if let Some(target_agent) = agent_opt
                    && let Err(response) = validate(target_agent)
                {
                    return response;
                }
                let Some(option) = transcript.option(OptionCategory::Model) else {
                    return Response::error(
                        ErrorCode::Unsupported,
                        format!("The agent in {pane} exposes no selectable models"),
                    );
                };
                let Some(choice) = option.find_choice(&requested_model) else {
                    let choices: Vec<ModelChoiceInfo> =
                        crate::chat::switch::model_choices(Some(option));
                    let available: Vec<&str> =
                        choices.iter().map(|choice| choice.id.as_str()).collect();
                    return Response::error(
                        ErrorCode::InvalidRequest,
                        format!(
                            "Unknown model `{requested_model}` for {}; available models: {}",
                            transcript.agent,
                            available.join(", ")
                        ),
                    );
                };
                let command = match agent_opt {
                    Some(target_agent) => Command::SwitchAgent {
                        agent: target_agent,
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
                if let Err(error) = view.chat_send_checked(&pane, &target, command, cx) {
                    return Response::error(ErrorCode::Failed, error.to_string());
                }
                let agent_name = current
                    .map(|agent| agent.name().to_owned())
                    .unwrap_or_else(|| transcript.agent.clone());
                Response::Chat {
                    reply: Reply::Switched {
                        pane_id: pane,
                        agent: agent_name,
                        model: Some(choice.name.clone()),
                        scheduled: false,
                    },
                }
            }
            (Some(same_agent), None) => {
                if let Err(response) = validate(same_agent) {
                    return response;
                }
                let command = Command::SwitchAgent {
                    agent: same_agent,
                    model: None,
                    when_idle: true,
                };
                if let Err(error) = view.chat_send_checked(&pane, &target, command, cx) {
                    return Response::error(ErrorCode::Failed, error.to_string());
                }
                Response::Chat {
                    reply: Reply::Switched {
                        pane_id: pane,
                        agent: same_agent.name().to_owned(),
                        model: transcript
                            .option(OptionCategory::Model)
                            .map(ConfigOption::current_name),
                        scheduled: false,
                    },
                }
            }
            (None, None) => Response::error(ErrorCode::Failed, "unreachable"),
        }
    })
}
