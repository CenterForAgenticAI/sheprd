use super::*;
use crate::config::{Config, preferences::Preference};
use sheprd_chat_protocol::Agent;

#[test]
fn lumen_requires_labs_even_when_a_host_explicitly_lists_it() {
    let mut config = Config::parse("[chat.host_agents]\n\"ssh:box\" = [\"moltis\"]\n").unwrap();
    let installed = [Agent::Codex, Agent::Moltis];
    let remote = Some("ssh:box");
    assert!(!config.features.lumen);
    assert_eq!(
        config.chat_agents_for_host(None).filter(&installed),
        [Agent::Codex]
    );
    assert!(
        config
            .chat_agents_for_host(remote)
            .filter(&installed)
            .is_empty()
    );

    config.features.lumen = true;
    assert_eq!(
        config.chat_agents_for_host(None).filter(&installed),
        installed
    );
    assert_eq!(
        config.chat_agents_for_host(remote).filter(&installed),
        [Agent::Moltis]
    );
}

#[test]
fn every_agent_is_offered_until_a_list_names_some() {
    assert_eq!(Config::parse("").unwrap().chat.agents, ChatAgents::All);
    let config = Config::parse("[chat]\nagents = [\"pi\", \"claude\"]\n").unwrap();
    // Kept in the table's order, whatever order the file names them in.
    assert_eq!(
        config.chat.agents,
        ChatAgents::Only(vec![Agent::Claude, Agent::Pi])
    );
    assert!(config.chat.agents.allows(Agent::Pi));
    assert!(!config.chat.agents.allows(Agent::Codex));
    assert_eq!(
        config
            .chat
            .agents
            .filter(&[Agent::Codex, Agent::Pi, Agent::Claude]),
        [Agent::Pi, Agent::Claude]
    );
    // An empty list, or one naming every agent, offers them all.
    assert_eq!(
        Config::parse("[chat]\nagents = []\n").unwrap().chat.agents,
        ChatAgents::All
    );
    let every: Vec<String> = Agent::ALL
        .iter()
        .map(|agent| format!("\"{}\"", agent.name()))
        .collect();
    let text = format!("[chat]\nagents = [{}]\n", every.join(", "));
    assert_eq!(Config::parse(&text).unwrap().chat.agents, ChatAgents::All);
    assert!(Config::parse("[chat]\nagents = [\"nobody\"]\n").is_err());
    assert!(Config::parse("[chat]\nagents = \"pi\"\n").is_err());
}

#[test]
fn toggling_keeps_the_last_agent_on_and_all_on_removes_the_list() {
    let pi = ChatAgents::only(&[Agent::Pi]);
    assert_eq!(pi.toggled(Agent::Pi), pi);
    let off = ChatAgents::All.toggled(Agent::Codex);
    assert!(!off.allows(Agent::Codex));
    assert!(off.allows(Agent::Pi));
    assert_eq!(off.toggled(Agent::Codex), ChatAgents::All);
    assert_eq!(
        pi.toggled(Agent::Claude),
        ChatAgents::Only(vec![Agent::Claude, Agent::Pi])
    );
}

#[test]
fn the_list_is_saved_beside_other_chat_settings_and_removed_when_all() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config-gpui.local.toml");
    std::fs::write(&path, "[chat]\nlayout = \"cards\"\n").unwrap();
    let pi = ChatAgents::only(&[Agent::Pi]);
    Config::save_preference_path(Preference::ChatAgents(pi.clone()), &path).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("agents = [\"pi\"]"), "{text}");
    let config = Config::parse(&text).unwrap();
    assert_eq!(config.chat.agents, pi);
    assert_eq!(config.chat.layout, ChatLayoutMode::Cards);

    Config::save_preference_path(Preference::ChatAgents(ChatAgents::All), &path).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(!text.contains("agents"), "{text}");
    assert_eq!(Config::parse(&text).unwrap().chat.agents, ChatAgents::All);
}

#[test]
fn every_agent_name_is_listed_for_errors() {
    let names: Vec<&str> = Agent::ALL.iter().map(|agent| agent.name()).collect();
    assert_eq!(names, Agent::NAMES);
}

#[test]
fn toggled_among_tracks_installed_subset_and_collapses_back_to_all() {
    let installed = [Agent::Claude, Agent::Codex];
    let claude_only = ChatAgents::All.toggled_among(Agent::Codex, &installed);
    assert_eq!(claude_only, ChatAgents::Only(vec![Agent::Claude]));
    // Last installed agent cannot be turned off.
    assert_eq!(
        claude_only.toggled_among(Agent::Claude, &installed),
        claude_only
    );
    // Turning the other installed agent back on clears the filter to All.
    assert_eq!(
        claude_only.toggled_among(Agent::Codex, &installed),
        ChatAgents::All
    );
}

#[test]
fn host_agents_parse_and_save_per_remote_host_without_affecting_local() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config-gpui.local.toml");
    std::fs::write(&path, "[chat]\nagents = [\"pi\"]\n").unwrap();

    let remote_pick = ChatAgents::only(&[Agent::Claude, Agent::Codex]);
    Config::save_preference_path(
        Preference::ChatHostAgents {
            host: "ssh:dev-box".into(),
            agents: remote_pick.clone(),
        },
        &path,
    )
    .unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    let config = Config::parse(&text).unwrap();
    assert_eq!(
        config.chat.agents_for_host(None),
        &ChatAgents::only(&[Agent::Pi])
    );
    assert_eq!(
        config.chat.agents_for_host(Some("ssh:dev-box")),
        &remote_pick
    );
    assert_eq!(
        config.chat.agents_for_host(Some("ssh:other-box")),
        &ChatAgents::All
    );

    // Setting back to All removes the host entry and the empty table.
    Config::save_preference_path(
        Preference::ChatHostAgents {
            host: "ssh:dev-box".into(),
            agents: ChatAgents::All,
        },
        &path,
    )
    .unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(!text.contains("host_agents"), "{text}");
    let config = Config::parse(&text).unwrap();
    assert!(config.chat.host_agents.is_empty());
    assert_eq!(
        config.chat.agents_for_host(None),
        &ChatAgents::only(&[Agent::Pi])
    );
}
