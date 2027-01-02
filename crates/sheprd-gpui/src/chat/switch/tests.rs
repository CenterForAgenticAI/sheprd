#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;
use crate::chat::pull_requests::tests::{chat, private_address};
use sheprd_chat_protocol::{Choice, Harnesses, Status, Turn};

fn gemini_transcript(working: bool) -> Transcript {
    let mut transcript = Transcript::new("Gemini");
    transcript.status = if working {
        Status::Working
    } else {
        Status::Idle
    };
    transcript.turn = working.then_some(Turn {
        started_ms: 1,
        automated: false,
        answered: false,
    });
    transcript.harnesses = Some(Harnesses {
        available: vec![Agent::Claude, Agent::Codex, Agent::Gemini],
        current: Some(Agent::Gemini),
    });
    transcript.options = vec![ConfigOption {
        category: OptionCategory::Model,
        description: None,
        id: "model".into(),
        kind: OptionKind::Select {
            choices: vec![
                Choice {
                    description: None,
                    group: Some("Google".into()),
                    id: "gemini-2.5-pro".into(),
                    name: "Gemini 2.5 Pro".into(),
                },
                Choice {
                    description: None,
                    group: Some("Google".into()),
                    id: "gemini-2.5-flash".into(),
                    name: "Gemini 2.5 Flash".into(),
                },
            ],
            current: "gemini-2.5-pro".into(),
        },
        name: "Model".into(),
    }];
    transcript
}

#[test]
fn lumen_switches_require_labs_but_the_current_agent_stays_available() {
    let mut transcript = gemini_transcript(false);
    transcript
        .harnesses
        .as_mut()
        .unwrap()
        .available
        .push(Agent::Moltis);
    let mut disabled = transcript.clone();
    filter_agents(&mut disabled, &Default::default());
    assert!(validate_agent(&disabled, Agent::Moltis).is_err());
    assert!(validate_agent(&disabled, Agent::Codex).is_ok());

    let mut enabled = transcript.clone();
    filter_agents(
        &mut enabled,
        &crate::config::Features {
            lumen: true,
            ..Default::default()
        },
    );
    assert!(validate_agent(&enabled, Agent::Moltis).is_ok());
    transcript.harnesses.as_mut().unwrap().current = Some(Agent::Moltis);
    filter_agents(&mut transcript, &Default::default());
    assert!(validate_agent(&transcript, Agent::Moltis).is_ok());
}

#[test]
fn listing_reports_current_agent_available_agents_and_models() {
    let dir = tempfile::tempdir().unwrap();
    let address = private_address(dir.path());
    let server = chat(&address, gemini_transcript(false), None);
    let reply = run_at(&address, None, None).unwrap();
    let Reply::SwitchOptions(info) = reply else {
        panic!("expected SwitchOptions, got {reply:?}");
    };
    let SwitchOptionsInfo {
        agent,
        current_agent,
        model,
        model_id,
        available_agents,
        models,
        ..
    } = *info;
    assert_eq!(agent, "Gemini");
    assert_eq!(current_agent.as_deref(), Some("gemini"));
    assert_eq!(model.as_deref(), Some("Gemini 2.5 Pro"));
    assert_eq!(model_id.as_deref(), Some("gemini-2.5-pro"));
    let names: Vec<&str> = available_agents.iter().map(|a| a.name.as_str()).collect();
    assert_eq!(names, ["claude", "codex", "gemini"]);
    assert_eq!(models.len(), 2);
    assert!(models[0].current);
    assert!(!models[1].current);
    server.join().unwrap();
}

#[test]
fn switching_agent_sends_switch_agent_and_marks_scheduled_mid_turn() {
    for (working, expect_scheduled) in [(false, false), (true, true)] {
        let dir = tempfile::tempdir().unwrap();
        let address = private_address(dir.path());
        let server = chat(&address, gemini_transcript(working), None);
        let reply = run_at(&address, Some(Agent::Claude), Some("opus".into())).unwrap();
        assert_eq!(
            reply,
            Reply::Switched {
                pane_id: "current".into(),
                agent: "claude".into(),
                model: Some("opus".into()),
                scheduled: expect_scheduled,
            }
        );
        let heard = server.join().unwrap();
        assert!(matches!(
            &heard[1],
            ClientMessage::Command {
                command: Command::SwitchAgent {
                    agent: Agent::Claude,
                    model: Some(model),
                    when_idle: true,
                },
                ..
            } if model == "opus"
        ));
    }
}

#[test]
fn switching_model_on_current_agent_resolves_name_and_sends_set_option() {
    let dir = tempfile::tempdir().unwrap();
    let address = private_address(dir.path());
    let server = chat(&address, gemini_transcript(true), None);
    let reply = run_at(&address, None, Some("Gemini 2.5 Flash".into())).unwrap();
    assert_eq!(
        reply,
        Reply::Switched {
            pane_id: "current".into(),
            agent: "gemini".into(),
            model: Some("Gemini 2.5 Flash".into()),
            scheduled: false,
        }
    );
    let heard = server.join().unwrap();
    assert!(matches!(
        &heard[1],
        ClientMessage::Command {
            command: Command::SetOption {
                id,
                value: OptionValue::Choice { id: choice },
            },
            ..
        } if id == "model" && choice == "gemini-2.5-flash"
    ));
}

#[test]
fn unknown_model_and_unavailable_agent_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let address = private_address(dir.path());
    let server = chat(&address, gemini_transcript(false), None);
    let err = run_at(&address, None, Some("gpt-99".into())).unwrap_err();
    assert!(
        matches!(
            err,
            crate::Error::Control(crate::control::Error::Rejected {
                code: ErrorCode::InvalidRequest,
                ref message,
            }) if message.contains("gemini-2.5-pro")
        ),
        "{err:?}"
    );
    server.join().unwrap();

    let dir2 = tempfile::tempdir().unwrap();
    let address = private_address(dir2.path());
    let server = chat(&address, gemini_transcript(false), None);
    let err = run_at(&address, Some(Agent::Pi), None).unwrap_err();
    assert!(
        matches!(
            err,
            crate::Error::Control(crate::control::Error::Rejected {
                code: ErrorCode::Unsupported,
                ref message,
            }) if message.contains("claude, codex, gemini")
        ),
        "{err:?}"
    );
    server.join().unwrap();
}

#[test]
fn read_only_chat_refuses_switching() {
    let dir = tempfile::tempdir().unwrap();
    let address = private_address(dir.path());
    let mut transcript = gemini_transcript(false);
    transcript.read_only = true;
    let server = chat(&address, transcript, None);
    let err = run_at(&address, Some(Agent::Claude), None).unwrap_err();
    assert!(matches!(
        err,
        crate::Error::Control(crate::control::Error::Rejected {
            code: ErrorCode::Unsupported,
            ..
        })
    ));
    server.join().unwrap();
}
