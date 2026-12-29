#![allow(clippy::unwrap_used)]
use super::*;

mod chat;
mod kept_failure;

fn picker(chosen: Landing) -> Picker {
    Picker::new(
        crate::teleport::host_for(&sheprd_client::ConnectTarget::Local).unwrap(),
        chosen,
        false,
    )
}

#[test]
fn the_remembered_agent_is_offered_while_the_host_is_looked_at() {
    let picker = picker(Landing::Agent(AgentKind::Claude));
    assert!(picker.looking());
    assert_eq!(
        picker.offered(Backend::CORE),
        [Landing::Terminal, Landing::Agent(AgentKind::Claude)]
    );
    assert_eq!(picker.chosen, Landing::Agent(AgentKind::Claude));
}

#[test]
fn installed_agents_follow_the_terminal_and_a_missing_choice_falls_back() {
    let mut picker = picker(Landing::Agent(AgentKind::Claude));
    picker.offer(Ok(vec![AgentKind::Codex, AgentKind::Pi]));
    assert!(!picker.looking());
    assert_eq!(picker.chosen, Landing::Terminal);
    assert_eq!(
        picker.offered(Backend::CORE),
        [
            Landing::Terminal,
            Landing::Agent(AgentKind::Codex),
            Landing::Agent(AgentKind::Pi),
        ]
    );
    assert!(picker.choose(Landing::Agent(AgentKind::Pi), Backend::CORE));
    assert_eq!(picker.chosen, Landing::Agent(AgentKind::Pi));
    assert!(!picker.choose(Landing::Agent(AgentKind::Claude), Backend::CORE));
    assert_eq!(picker.chosen, Landing::Agent(AgentKind::Pi));
}

#[test]
fn an_installed_choice_is_kept() {
    let mut picker = picker(Landing::Agent(AgentKind::Claude));
    picker.offer(Ok(vec![AgentKind::Claude]));
    assert_eq!(picker.chosen, Landing::Agent(AgentKind::Claude));
}

#[test]
fn a_failed_lookup_offers_every_agent() {
    let mut picker = picker(Landing::Agent(AgentKind::Codex));
    picker.offer(Err(sheprd_client::Error::Disconnected));
    assert_eq!(picker.chosen, Landing::Agent(AgentKind::Codex));
    assert_eq!(
        picker.offered(Backend::CORE).len(),
        AgentKind::ALL.len() + 1
    );
}

#[test]
fn agent_names_are_ones_herdr_accepts() {
    for kind in AgentKind::ALL {
        let name = agent_name(kind);
        assert!(name.len() <= 32, "{name}");
        assert!(
            name.starts_with(|ch: char| ch.is_ascii_lowercase()),
            "{name}"
        );
        assert!(
            name.chars()
                .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-'),
            "{name}"
        );
    }
}

#[test]
fn only_a_created_root_pane_is_landed_in() {
    let created = serde_json::json!({"result":{"type":"worktree_created",
        "root_pane":{"pane_id":"p9","terminal_id":"t_42"}}});
    assert_eq!(root_pane(&created), Some(("p9", Some("t_42"))));
    // Without the terminal's identity a busy shell is not retried.
    let older = serde_json::json!({"result":{"type":"worktree_created",
        "root_pane":{"pane_id":"p9"}}});
    assert_eq!(root_pane(&older), Some(("p9", None)));
    let opened = serde_json::json!({"result":{"type":"worktree_opened",
        "root_pane":{"pane_id":"p9"}}});
    assert_eq!(root_pane(&opened), None);
    let refused = serde_json::json!({"error":{"code":"worktree_create_failed"}});
    assert_eq!(root_pane(&refused), None);
    let blank = serde_json::json!({"result":{"type":"worktree_created",
        "root_pane":{"pane_id":""}}});
    assert_eq!(root_pane(&blank), None);
}

/// Herdr 1 starts the stock Pi whatever build is selected, so each backend
/// offers Pi where the build it starts is installed. A choice one backend
/// cannot start waits for the other.
#[test]
fn pi_is_offered_where_the_backend_starts_an_installed_build() {
    let pi = Landing::Agent(AgentKind::Pi);
    for (found, starts, lacks) in [
        ("pi", Backend::HERDR, Backend::CORE),
        ("pi-bolt", Backend::CORE, Backend::HERDR),
    ] {
        let mut picker = picker(pi);
        picker.prompt = Some("Fix the login".into());
        picker.offer_found(Ok(Installed::of(
            &[found.to_owned()],
            Some(PiProgram::PiBolt),
        )));
        assert_eq!(picker.offered(starts), [Landing::Terminal, pi]);
        assert_eq!(picker.offered(lacks), [Landing::Terminal]);
        let launch = Launch::new(&picker, lacks);
        assert_eq!((launch.landing, launch.prompt), (Landing::Terminal, None));
        assert!(!picker.choose(pi, lacks));
        assert_eq!(Launch::new(&picker, starts).landing, pi);
    }
}

/// The dialog's prompt rides to the agent the checkout lands in; a shell
/// has nothing to ask, so its launch keeps none.
#[test]
fn a_launch_carries_the_prompt_only_to_an_agent() {
    let mut chosen = picker(Landing::Agent(AgentKind::Claude));
    chosen.prompt = Some("Fix the login".into());
    assert_eq!(
        Launch::new(&chosen, Backend::CORE).prompt.as_deref(),
        Some("Fix the login")
    );
    chosen.chosen = Landing::Chat(Agent::Codex);
    assert_eq!(
        Launch::new(&chosen, Backend::CORE).prompt.as_deref(),
        Some("Fix the login")
    );
    chosen.chosen = Landing::Terminal;
    assert_eq!(Launch::new(&chosen, Backend::CORE).prompt, None);
}
