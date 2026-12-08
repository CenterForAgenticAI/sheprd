use sheprd_chat_protocol::{Agent, AuthState};

use super::{Error, Manager, parse_agent_param};

#[test]
fn snapshot_lists_installable_agents_and_installed_non_installable_ones() {
    let manager = Manager::default();
    let status = manager.snapshot(&[Agent::Claude, Agent::Antigravity], false);
    let ids: Vec<&str> = status.agents.iter().map(|a| a.id.as_str()).collect();
    assert!(ids.contains(&"claude"));
    assert!(ids.contains(&"codex"));
    assert!(ids.contains(&"gemini"));
    assert!(ids.contains(&"antigravity"));
    assert!(!ids.contains(&"muse"));

    let claude = status.agents.iter().find(|a| a.id == "claude").unwrap();
    assert!(claude.installed);
    assert_eq!(
        claude.installable,
        sheprd_client::agent_manage::install::is_installable(Agent::Claude)
    );
    assert!(!claude.auth_methods.is_empty());

    let codex = status.agents.iter().find(|a| a.id == "codex").unwrap();
    assert!(!codex.installed);
    assert!(codex.installable);
    assert!(codex.auth_methods.is_empty());
}

#[test]
fn api_key_auth_flow_transitions_and_cancels() {
    let manager = Manager::default();
    manager.start_auth(Agent::Claude, "api_key", false).unwrap();
    let status = manager.snapshot(&[Agent::Claude], false);
    let claude = status.agents.iter().find(|a| a.id == "claude").unwrap();
    let prompt = claude.auth.as_ref().expect("active auth prompt");
    assert!(matches!(
        prompt.state,
        AuthState::InProgress {
            expects_code: true,
            ..
        }
    ));

    // Rejects invalid empty or newline code before mutating state.
    assert!(matches!(
        manager.submit_auth(Agent::Claude, "   ", false),
        Err(Error::InvalidCode)
    ));
    assert!(matches!(
        manager.submit_auth(Agent::Claude, "sk-ant\nEVIL=1", false),
        Err(Error::InvalidCode)
    ));

    manager.cancel_auth(Agent::Claude);
    let after = manager.snapshot(&[Agent::Claude], false);
    assert!(
        after
            .agents
            .iter()
            .find(|a| a.id == "claude")
            .unwrap()
            .auth
            .is_none()
    );
}

#[test]
fn demo_mode_returns_synthetic_agents_and_refuses_mutations() {
    let manager = Manager::default();
    let status = manager.snapshot(&[], true);
    assert!(!status.agents.is_empty());
    assert!(matches!(
        manager.start_install(Agent::Gemini, true),
        Err(Error::DemoMode)
    ));
    assert!(matches!(
        manager.start_auth(Agent::Claude, "api_key", true),
        Err(Error::DemoMode)
    ));
    assert!(matches!(
        manager.submit_auth(Agent::Claude, "sk-test", true),
        Err(Error::DemoMode)
    ));
}

#[test]
fn rejects_unknown_agent_and_non_installable_agent() {
    let manager = Manager::default();
    assert!(matches!(
        parse_agent_param("not-a-real-agent"),
        Err(Error::UnknownAgent)
    ));
    assert!(matches!(
        manager.start_install(Agent::Antigravity, false),
        Err(Error::CannotInstall)
    ));
    assert!(matches!(
        manager.start_auth(Agent::Claude, "invalid_method", false),
        Err(Error::UnsupportedMethod)
    ));
}

#[tokio::test]
async fn abandoned_auth_expires_without_client_polling() {
    let manager = Manager::with_auth_ttl(std::time::Duration::from_millis(40));
    manager.start_auth(Agent::Claude, "api_key", false).unwrap();
    assert!(manager.lock_auths().contains_key(&Agent::Claude));

    tokio::time::sleep(std::time::Duration::from_millis(120)).await;
    assert!(
        !manager.lock_auths().contains_key(&Agent::Claude),
        "abandoned auth entry must be reaped automatically even without snapshot polling"
    );
}
