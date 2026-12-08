use super::*;
use crate::protocol::{Call, Caller, Request, Response};

#[test]
fn chat_switch_op_and_replies_round_trip() {
    let list_op: ChatOp = serde_json::from_str(r#"{"op":"switch"}"#).unwrap();
    assert_eq!(
        list_op,
        ChatOp::Switch {
            agent: None,
            model: None,
            pane: None,
        }
    );

    let switch_request = Request::Chat(Call {
        caller: Caller::default(),
        op: ChatOp::Switch {
            agent: Some("claude".into()),
            model: Some("opus".into()),
            pane: Some("core:t3".into()),
        },
    });
    let encoded = serde_json::to_string(&switch_request).unwrap();
    assert_eq!(
        serde_json::from_str::<Request>(&encoded).unwrap(),
        switch_request
    );

    let options = Response::Chat {
        reply: Reply::SwitchOptions(Box::new(SwitchOptionsInfo {
            pane_id: "core:t3".into(),
            agent: "Gemini".into(),
            current_agent: Some("gemini".into()),
            model: Some("Gemini 2.5 Pro".into()),
            model_id: Some("gemini-2.5-pro".into()),
            available_agents: vec![
                SwitchAgentInfo {
                    name: "claude".into(),
                    display_name: "Claude".into(),
                    current: false,
                    models: vec![ModelChoiceInfo {
                        id: "claude-opus-4-6".into(),
                        name: "Claude Opus".into(),
                        group: None,
                        current: false,
                    }],
                },
                SwitchAgentInfo {
                    name: "gemini".into(),
                    display_name: "Gemini".into(),
                    current: true,
                    models: vec![ModelChoiceInfo {
                        id: "gemini-2.5-pro".into(),
                        name: "Gemini 2.5 Pro".into(),
                        group: None,
                        current: true,
                    }],
                },
            ],
            models: vec![ModelChoiceInfo {
                id: "gemini-2.5-pro".into(),
                name: "Gemini 2.5 Pro".into(),
                group: None,
                current: true,
            }],
        })),
    };
    let encoded = serde_json::to_string(&options).unwrap();
    assert_eq!(serde_json::from_str::<Response>(&encoded).unwrap(), options);

    let switched = Response::Chat {
        reply: Reply::Switched {
            pane_id: "core:t3".into(),
            agent: "claude".into(),
            model: Some("opus".into()),
            scheduled: true,
        },
    };
    let encoded = serde_json::to_string(&switched).unwrap();
    assert_eq!(
        serde_json::from_str::<Response>(&encoded).unwrap(),
        switched
    );
}

#[test]
fn valid_model_checks_empty_and_length_bounds() {
    assert!(!valid_model(""));
    assert!(!valid_model("   "));
    assert!(valid_model("claude-opus-4-6"));
    assert!(valid_model(&"m".repeat(MAX_MODEL_NAME)));
    assert!(!valid_model(&"m".repeat(MAX_MODEL_NAME + 1)));
}

#[test]
fn switch_wait_seconds_applies_only_to_mutating_switches() {
    assert_eq!(
        ChatOp::Switch {
            agent: None,
            model: None,
            pane: None,
        }
        .wait_seconds(),
        0
    );
    assert_eq!(
        ChatOp::Switch {
            agent: Some("claude".into()),
            model: None,
            pane: None,
        }
        .wait_seconds(),
        SWITCH_WAIT_SECONDS
    );
    assert_eq!(
        ChatOp::Switch {
            agent: None,
            model: Some("opus".into()),
            pane: None,
        }
        .wait_seconds(),
        SWITCH_WAIT_SECONDS
    );
}
