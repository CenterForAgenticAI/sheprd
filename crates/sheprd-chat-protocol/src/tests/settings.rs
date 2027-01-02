use super::*;

fn select(id: &str, category: OptionCategory, current: &str) -> ConfigOption {
    ConfigOption {
        category,
        description: None,
        id: id.into(),
        kind: OptionKind::Select {
            choices: vec![Choice {
                description: None,
                group: None,
                id: current.into(),
                name: current.into(),
            }],
            current: current.into(),
        },
        name: id.into(),
    }
}

fn chat() -> Transcript {
    let mut transcript = Transcript::new("Claude");
    transcript.auto_accept = true;
    transcript.modes = Some(Modes {
        available: Vec::new(),
        current: "plan".into(),
    });
    transcript.options = vec![
        select("effort", OptionCategory::ThoughtLevel, "high"),
        select("other", OptionCategory::Other, "x"),
        select("model", OptionCategory::Model, "opus"),
        ConfigOption {
            category: OptionCategory::ModelConfig,
            description: None,
            id: "fast".into(),
            kind: OptionKind::Toggle { current: true },
            name: "Fast".into(),
        },
    ];
    transcript
}

#[test]
fn settings_carry_the_model_first_and_leave_unknown_kinds_out() {
    let settings = Settings::of(Agent::Claude, &chat());
    assert!(settings.is_for(Agent::Claude));
    assert!(!settings.is_for(Agent::Codex));
    assert!(settings.auto_accept);
    assert_eq!(settings.mode.as_deref(), Some("plan"));
    let ids: Vec<&str> = settings.options.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, ["model", "fast", "effort"]);
    assert_eq!(
        settings.options[1].value,
        OptionValue::Toggle { value: true }
    );
}

#[test]
fn settings_round_trip_through_the_variable() {
    let settings = Settings::of(Agent::Claude, &chat());
    let text = settings.encode().unwrap();
    assert_eq!(Settings::decode(&text).unwrap(), settings);
}

#[test]
fn settings_past_the_limit_are_refused_both_ways() {
    let mut settings = Settings::of(Agent::Claude, &chat());
    settings.mode = Some("m".repeat(MAX_SETTINGS));
    assert!(matches!(
        settings.encode(),
        Err(Error::SettingsLimit { .. })
    ));
    let long = format!("{{\"agent\":\"{}\"}}", "a".repeat(MAX_SETTINGS));
    assert!(matches!(
        Settings::decode(&long),
        Err(Error::SettingsLimit { .. })
    ));
    assert!(matches!(Settings::decode("not json"), Err(Error::Json(_))));
}

#[test]
fn current_choice_reads_the_category_select() {
    let mut transcript = chat();
    transcript.options.insert(
        0,
        ConfigOption {
            category: OptionCategory::ThoughtLevel,
            description: None,
            id: "thinking".into(),
            kind: OptionKind::Toggle { current: true },
            name: "Thinking".into(),
        },
    );
    transcript
        .options
        .push(select("model", OptionCategory::Model, "opus"));
    assert_eq!(
        transcript.current_choice(OptionCategory::ThoughtLevel),
        Some("high")
    );
    assert_eq!(
        transcript.current_choice(OptionCategory::Model),
        Some("opus")
    );
    assert_eq!(transcript.current_choice(OptionCategory::Mode), None);
}

#[test]
fn a_new_chat_copies_the_same_agent_and_takes_a_named_model() {
    let own = (Agent::Claude, Settings::of(Agent::Claude, &chat()));
    let start = |agent, model| Settings::starting(agent, Some(&own), model);
    assert_eq!(start(Agent::Claude, None), Some(own.1.clone()));
    assert_eq!(start(Agent::Codex, None), None);
    let named = start(Agent::Claude, Some(" sonnet ")).unwrap();
    assert_eq!(named.model.as_deref(), Some("sonnet"));
    assert_eq!(named.mode, own.1.mode);
    let other = start(Agent::Codex, Some("gpt")).unwrap();
    assert!(other.is_for(Agent::Codex));
    assert!(!other.auto_accept && other.mode.is_none() && other.options.is_empty());
    assert_eq!(Settings::starting(Agent::Pi, None, Some("  ")), None);
}

#[test]
fn a_named_model_is_forgotten_wherever_the_chat_left_it() {
    let model = |current: &str| {
        let mut option = select("model", OptionCategory::Model, "opus");
        let OptionKind::Select {
            choices,
            current: now,
        } = &mut option.kind
        else {
            unreachable!();
        };
        let sonnet = Choice {
            id: "sonnet".into(),
            name: "Sonnet".into(),
            ..choices[0].clone()
        };
        choices.push(sonnet);
        *now = current.into();
        Change::Options {
            options: vec![option],
        }
    };
    let status = |status: Status| Change::Status { status };
    let mut client = Transcript::new("Claude");
    client.named_model = Some("Sonnet".into());
    // The agent's own model, then the named one, while it starts.
    for change in [model("opus"), model("sonnet"), status(Status::Idle)] {
        client.apply(&change).unwrap();
        assert_eq!(client.named_model.as_deref(), Some("Sonnet"));
    }
    // Picking it again after another is an ordinary pick.
    client.apply(&model("opus")).unwrap();
    client.apply(&model("sonnet")).unwrap();
    assert_eq!(client.named_model, None);
    assert_eq!(Settings::of(Agent::Claude, &client).model, None);

    // One the agent never took is forgotten once the chat is ready.
    client.status = Status::Starting;
    client.named_model = Some("Sonnet".into());
    client.apply(&model("opus")).unwrap();
    client.apply(&status(Status::Idle)).unwrap();
    assert_eq!(client.named_model, None);
}

#[test]
fn lumen_carries_the_chosen_model_across_helper_versions() {
    let agent = Agent::Moltis;
    let mut settings = Settings::starting(agent, None, Some("North")).unwrap();
    assert_eq!(settings.agent, "moltis");
    for name in ["moltis", "lumen"] {
        settings.agent = name.into();
        let decoded = Settings::decode(&settings.encode().unwrap()).unwrap();
        assert!(decoded.is_for(agent));
        assert!(!decoded.is_for(Agent::Codex));
        assert_eq!(decoded.model.as_deref(), Some("North"));
    }
}
