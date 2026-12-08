use super::*;

#[test]
fn switch_agent_wire_form_round_trips() {
    let minimal = Command::SwitchAgent {
        agent: Agent::Claude,
        model: None,
        when_idle: false,
    };
    let encoded = serde_json::to_value(&minimal).unwrap();
    assert_eq!(
        encoded,
        serde_json::json!({
            "command": "switch_agent",
            "agent": "claude",
        })
    );
    assert_eq!(serde_json::from_value::<Command>(encoded).unwrap(), minimal);

    let full = Command::SwitchAgent {
        agent: Agent::Claude,
        model: Some("claude-opus-4-6".into()),
        when_idle: true,
    };
    let encoded = serde_json::to_value(&full).unwrap();
    assert_eq!(
        encoded,
        serde_json::json!({
            "command": "switch_agent",
            "agent": "claude",
            "model": "claude-opus-4-6",
            "when_idle": true,
        })
    );
    assert_eq!(serde_json::from_value::<Command>(encoded).unwrap(), full);
}

#[test]
fn find_choice_prefers_exact_id_then_case_insensitive_id_then_name() {
    let option = ConfigOption {
        category: OptionCategory::Model,
        description: None,
        id: "model".into(),
        kind: OptionKind::Select {
            choices: vec![
                Choice {
                    description: None,
                    group: Some("Google".into()),
                    id: "google/gemini-2.5-pro".into(),
                    name: "Gemini 2.5 Pro".into(),
                },
                Choice {
                    description: None,
                    group: Some("Anthropic".into()),
                    id: "anthropic/claude-opus-4-6".into(),
                    name: "Claude Opus".into(),
                },
            ],
            current: "google/gemini-2.5-pro".into(),
        },
        name: "Model".into(),
    };

    assert_eq!(
        option
            .find_choice("anthropic/claude-opus-4-6")
            .map(|c| c.id.as_str()),
        Some("anthropic/claude-opus-4-6")
    );
    assert_eq!(
        option
            .find_choice("  ANTHROPIC/CLAUDE-OPUS-4-6 ")
            .map(|c| c.id.as_str()),
        Some("anthropic/claude-opus-4-6")
    );
    assert_eq!(
        option.find_choice("claude opus").map(|c| c.id.as_str()),
        Some("anthropic/claude-opus-4-6")
    );
    assert_eq!(option.find_choice(""), None);
    assert_eq!(option.find_choice("   "), None);
    assert_eq!(option.find_choice("nonexistent"), None);

    let toggle = ConfigOption {
        category: OptionCategory::Other,
        description: None,
        id: "fast".into(),
        kind: OptionKind::Toggle { current: false },
        name: "Fast".into(),
    };
    assert_eq!(toggle.find_choice("true"), None);
}
