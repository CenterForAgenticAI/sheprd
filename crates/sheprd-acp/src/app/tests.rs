use super::{
    auth_method::{antigravity_auth_method_for, gemini_auth_method_for},
    *,
};

#[test]
fn antigravity_auth_uses_explicit_method_then_configured_credentials() {
    assert_eq!(
        antigravity_auth_method_for(None, false, false),
        "oauth-personal"
    );
    assert_eq!(
        antigravity_auth_method_for(None, true, false),
        "gemini-api-key"
    );
    assert_eq!(
        antigravity_auth_method_for(None, false, true),
        "agent-platform"
    );
    assert_eq!(
        antigravity_auth_method_for(Some("oauth-business"), true, true),
        "oauth-business"
    );
}

#[test]
fn gemini_auth_uses_explicit_method_then_configured_credentials() {
    assert_eq!(
        gemini_auth_method_for(None, false, false, false),
        "oauth-personal"
    );
    assert_eq!(
        gemini_auth_method_for(None, true, false, false),
        "gemini-api-key"
    );
    assert_eq!(
        gemini_auth_method_for(None, false, true, false),
        "vertex-ai"
    );
    assert_eq!(gemini_auth_method_for(None, false, false, true), "gateway");
    assert_eq!(
        gemini_auth_method_for(Some("oauth-personal"), true, true, true),
        "oauth-personal"
    );
}

#[test]
fn terminal_launches_and_switches_pin_moltis_but_embedded_chats_keep_their_profile() {
    use crate::agents::Agent;
    let launch = |agent, headless, history| {
        builtin(agent, None, true, history, (false, &[]), None, headless)
            .start
            .env
    };
    let pin = ("SHEPRD_PROVIDER_PROFILE", "sheprd".to_owned());
    for history in [Some(std::path::Path::new(".")), None] {
        assert!(launch(Agent::Moltis, false, history).contains(&pin));
        assert!(launch(Agent::Moltis, true, history).is_empty());
        assert!(!launch(Agent::Codex, false, history).contains(&pin));
    }
}

#[test]
fn choose_offers_antigravity() {
    let choices = choices_from(
        crate::agents::Agent::Claude,
        &[
            crate::agents::Agent::Antigravity,
            crate::agents::Agent::Gemini,
        ],
    );
    assert!(choices.contains(&crate::agents::Agent::Antigravity));
    assert!(choices.contains(&crate::agents::Agent::Claude));
    assert!(choices.contains(&crate::agents::Agent::Gemini));
}

#[test]
fn a_headless_chat_fails_unless_its_agent_ended_as_expected() {
    assert!(headless_result(true).is_ok());
    let error = headless_result(false).unwrap_err();
    assert!(matches!(
        error.downcast_ref::<crate::Error>(),
        Some(crate::Error::AgentEnded)
    ));
}

fn extra() -> crate::mcp::Server {
    crate::mcp::Server::parse(
        r#"{"name": "diagrams", "command": "/bin/moonframe", "args": [], "env": []}"#,
    )
    .unwrap()
}

#[test]
fn claude_codex_and_pi_get_the_chat_s_mcp_servers() {
    use crate::agents::Agent;
    let servers = [extra()];
    let text = |args: Vec<std::ffi::OsString>| {
        args.iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect::<Vec<_>>()
    };
    let claude = native(Agent::Claude, None, &servers);
    let args = text(claude.args);
    let at = args.iter().position(|arg| arg == "--mcp-config").unwrap();
    assert!(args[at + 1].contains(r#""diagrams""#), "{args:?}");
    assert!(claude.given);
    let codex = native(Agent::Codex, None, &servers);
    assert!(
        text(codex.args).contains(&r#"mcp_servers.diagrams.command="/bin/moonframe""#.to_owned())
    );
    assert!(codex.given);
    let claude_empty = native(Agent::Claude, None, &[]);
    assert!(!text(claude_empty.args).contains(&"--mcp-config".to_owned()) && !claude_empty.given);
    let pi = native(Agent::Pi, None, &servers);
    assert!(pi.given);
    let pi_args = text(pi.args);
    assert!(
        pi_args.iter().any(|arg| arg.ends_with("sheprd-mcp.js")),
        "{pi_args:?}"
    );
    let pi_env = pi
        .env
        .iter()
        .find(|(key, _)| *key == crate::pi::MCP_SERVERS_ENV)
        .map(|(_, value)| value.as_str())
        .unwrap();
    assert!(pi_env.contains(r#""diagrams""#), "{pi_env}");
    let pi_empty = native(Agent::Pi, None, &[]);
    assert!(!pi_empty.given);
    assert!(pi_empty.env.is_empty());
}

#[test]
fn a_custom_command_gets_the_chat_s_mcp_servers_in_its_session() {
    let mut options = Options::command("goose".into(), vec!["acp".into()]);
    let cwd = std::path::Path::new("/");
    assert_eq!(agent(&options, cwd, &[]).given, crate::mcp::Given::Not);
    options.mcp_servers = vec![extra()];
    let given = agent(&options, cwd, &options.mcp_servers).given;
    assert_eq!(given, crate::mcp::Given::InSession(vec![extra()]));
    assert!(!given.reads());
}

#[test]
fn an_agent_started_again_keeps_its_arguments_and_a_switch_drops_them() {
    use crate::agents::Agent;
    let args = vec![
        std::ffi::OsString::from("--model"),
        std::ffi::OsString::from("m"),
    ];
    let mut relaunch = Relaunch::new(&AgentChoice::Builtin {
        agent: Agent::Pi,
        args: args.clone(),
    });
    assert_eq!(relaunch.args(Agent::Pi), args);
    assert_eq!(relaunch.args(Agent::Pi), args);
    assert!(relaunch.args(Agent::Claude).is_empty());
    // Switching back does not bring them back.
    assert!(relaunch.args(Agent::Pi).is_empty());
    let mut command = Relaunch::new(&AgentChoice::Command {
        program: "agent".into(),
        args: vec!["x".into()],
    });
    assert!(command.args(Agent::Pi).is_empty());
}
