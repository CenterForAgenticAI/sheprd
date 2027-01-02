use super::*;

#[test]
fn names_round_trip_and_are_unique() {
    for agent in Agent::ALL {
        assert_eq!(agent.name().parse::<Agent>(), Ok(*agent));
        assert_eq!(agent.to_string(), agent.name());
        assert!(!agent.display_name().is_empty());
        assert!(!agent.login_hint().is_empty());
        assert_eq!(agent.candidates().is_empty(), *agent == Agent::Moltis);
    }
    let mut names: Vec<_> = Agent::ALL.iter().map(|agent| agent.name()).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), Agent::ALL.len());
    assert_eq!("nope".parse::<Agent>(), Err(UnknownAgent));
    assert!(Agent::names().contains("claude"));
}

#[test]
fn omp_is_a_separate_chat_agent_with_its_own_acp_command() {
    assert_eq!(
        serde_json::from_str::<Agent>(r#""omp""#).unwrap(),
        Agent::Omp
    );
    assert_eq!(Agent::Omp.candidates(), &[("omp", &["acp"][..])]);
    assert_eq!(PiProgram::from_name("omp"), None);
}

#[test]
fn pi_program_names_round_trip_and_are_unique() {
    for program in PiProgram::ALL {
        assert_eq!(PiProgram::from_name(program.name()), Some(*program));
        assert!(!program.label().is_empty());
    }
    let mut names: Vec<_> = PiProgram::ALL
        .iter()
        .map(|program| program.name())
        .collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), PiProgram::ALL.len());
    assert_eq!(PiProgram::from_name("nope"), None);
    assert_eq!(PiProgram::default(), PiProgram::Pi);
}

#[test]
fn pi_program_config_accepts_only_known_names() {
    assert_eq!(
        serde_json::from_str::<PiProgram>("\"pi-bolt\"").ok(),
        Some(PiProgram::PiBolt)
    );
    assert!(serde_json::from_str::<PiProgram>("\"pig2\"").is_err());
}

#[test]
fn external_agents_match_the_sheprd_catalog() {
    let entries = moonkit_agents::Catalog::Sheprd.entries();
    assert_eq!(
        entries
            .map(|entry| entry.agent().name())
            .collect::<Vec<_>>(),
        Agent::NAMES
            .iter()
            .copied()
            .filter(|name| *name != Agent::Moltis.name())
            .collect::<Vec<_>>()
    );
    for name in ["augment", "kiro", "claude-code", "Codex", " pi"] {
        assert_eq!(name.parse::<Agent>(), Err(UnknownAgent));
        assert!(serde_json::from_value::<Agent>(serde_json::json!(name)).is_err());
    }
}

#[test]
fn lumen_advertises_one_name_and_keeps_saved_threads_readable() {
    let agent = Agent::Moltis;
    assert_eq!(agent.name(), "lumen");
    assert_eq!(agent.display_name(), "Lumen");
    assert_eq!(serde_json::to_value(agent).unwrap(), "moltis");
    for name in ["moltis", "lumen"] {
        assert_eq!(name.parse(), Ok(agent));
        let raw = serde_json::json!({"agents": [{"agent": name}]});
        let report = HostAgents::parse(raw.to_string().as_bytes()).unwrap();
        assert_eq!(report.agent_list(), [agent]);
        assert_eq!(
            serde_json::to_value(report).unwrap()["agents"][0]["agent"],
            "lumen"
        );
    }
    assert!(!Agent::NAMES.contains(&"moltis"));
}
