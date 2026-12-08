use sheprd_chat_protocol::Agent;

use super::{
    auth::{
        extract_device_code, extract_url_for_agent, is_authenticated_in, load_env_file,
        methods_for, save_api_key_to, strip_ansi,
    },
    install::{is_installable, is_installable_unix, unix_install_script},
};

#[test]
fn extracts_urls_and_device_codes_through_ansi() {
    let raw = "\x1b[1mOpen https://auth.openai.com/codex/device and enter code \x1b[32mWDJB-MJHT\x1b[0m.\n";
    let clean = strip_ansi(raw);
    assert_eq!(
        extract_url_for_agent(Agent::Codex, &clean).as_deref(),
        Some("https://auth.openai.com/codex/device")
    );
    assert_eq!(extract_device_code(&clean).as_deref(), Some("WDJB-MJHT"));
}

#[test]
fn rejects_untrusted_or_lookalike_sign_in_urls() {
    assert_eq!(
        extract_url_for_agent(Agent::Claude, "Sign in at https://attacker.example/login"),
        None
    );
    assert_eq!(
        extract_url_for_agent(Agent::Codex, "https://openai.com.evil.example/codex/device"),
        None
    );
    assert_eq!(
        extract_url_for_agent(Agent::Codex, "https://auth.openai.com@evil.example/login"),
        None
    );
    assert_eq!(
        extract_url_for_agent(Agent::Copilot, "https://claude.ai/login"),
        None
    );
    assert_eq!(
        extract_url_for_agent(
            Agent::Copilot,
            "Visit https://github.com/login/device to continue"
        )
        .as_deref(),
        Some("https://github.com/login/device")
    );
    assert_eq!(
        extract_url_for_agent(
            Agent::Claude,
            "Open https://claude.ai/oauth/authorize?client_id=123"
        )
        .as_deref(),
        Some("https://claude.ai/oauth/authorize?client_id=123")
    );
}

#[test]
fn saves_and_reloads_api_key_privately() -> Result<(), Box<dyn std::error::Error>> {
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("claude.env");
    let var = save_api_key_to(tmp.path(), &path, Agent::Claude, "sk-ant-test-123")?;
    assert_eq!(var, "ANTHROPIC_API_KEY");
    let loaded = load_env_file(&path);
    assert_eq!(
        loaded,
        vec![("ANTHROPIC_API_KEY".to_owned(), "sk-ant-test-123".to_owned())]
    );
    Ok(())
}

#[test]
fn every_builtin_agent_has_at_least_one_auth_method() {
    for agent in Agent::ALL {
        assert!(
            !methods_for(*agent).is_empty(),
            "agent {} missing auth methods",
            agent.name()
        );
    }
}

#[test]
fn passive_auth_detects_saved_env_and_cli_credentials() -> Result<(), Box<dyn std::error::Error>> {
    let tmp = tempfile::tempdir()?;
    let home = tmp.path();
    let no_env = |_: &str| None;

    assert!(!is_authenticated_in(Agent::Claude, Some(home), no_env));
    assert!(!is_authenticated_in(Agent::Codex, Some(home), no_env));
    assert!(!is_authenticated_in(Agent::Gemini, Some(home), no_env));

    // Saved ~/.herdr/agent-env/claude.env marks Claude authenticated.
    let env_dir = home.join(".herdr").join("agent-env");
    save_api_key_to(
        &env_dir,
        &env_dir.join("claude.env"),
        Agent::Claude,
        "sk-ant-123",
    )?;
    assert!(is_authenticated_in(Agent::Claude, Some(home), no_env));

    // Standard CLI auth file marks Codex authenticated.
    std::fs::create_dir_all(home.join(".codex"))?;
    std::fs::write(home.join(".codex").join("auth.json"), "{\"token\":\"ok\"}")?;
    assert!(is_authenticated_in(Agent::Codex, Some(home), no_env));

    // Env variable marks Gemini authenticated.
    assert!(is_authenticated_in(Agent::Gemini, Some(home), |k| {
        (k == "GEMINI_API_KEY").then(|| "AIza-test".to_owned())
    }));

    // Kimi Code CLI default credentials location (~/.kimi-code/credentials/kimi-code.json).
    assert!(!is_authenticated_in(Agent::Kimi, Some(home), no_env));
    let kimi_default = home.join(".kimi-code").join("credentials");
    std::fs::create_dir_all(&kimi_default)?;
    std::fs::write(
        kimi_default.join("kimi-code.json"),
        "{\"access_token\":\"ok\"}",
    )?;
    assert!(is_authenticated_in(Agent::Kimi, Some(home), no_env));

    // Kimi Code CLI respects KIMI_CODE_HOME override.
    let custom_kimi = tmp.path().join("custom-kimi");
    let custom_creds = custom_kimi.join("credentials");
    std::fs::create_dir_all(&custom_creds)?;
    std::fs::write(
        custom_creds.join("kimi-code.json"),
        "{\"access_token\":\"ok\"}",
    )?;
    let empty_home = tmp.path().join("empty-home");
    std::fs::create_dir_all(&empty_home)?;
    assert!(!is_authenticated_in(Agent::Kimi, Some(&empty_home), no_env));
    assert!(is_authenticated_in(Agent::Kimi, Some(&empty_home), |k| {
        (k == "KIMI_CODE_HOME").then(|| custom_kimi.to_string_lossy().into_owned())
    }));

    Ok(())
}

#[test]
fn install_scripts_are_pinned_and_never_pipe_remote_scripts_to_shell() {
    for agent in Agent::ALL {
        if is_installable_unix(*agent) {
            let script = unix_install_script(*agent)
                .unwrap_or_else(|| panic!("missing script for {}", agent.name()));
            assert!(script.contains("SHEPRD_STEP:"));
            assert!(script.contains("$HOME/.local/bin"));
            assert!(
                !script.contains("| bash")
                    && !script.contains("| sh ")
                    && !script.contains("| sh\n")
                    && !script.ends_with("| sh"),
                "script for {} must not pipe unpinned remote code into a shell",
                agent.name()
            );
        } else {
            assert!(unix_install_script(*agent).is_none());
            assert!(!is_installable(*agent));
        }
    }
}

#[cfg(unix)]
#[test]
fn timed_out_install_kills_process_group_without_hanging_on_child_pipes() {
    let mut cmd = crate::new_command("/bin/sh");
    // Spawn a background child that inherits stdout/stderr pipes and sleeps.
    cmd.args(["-c", "sleep 30 & wait"]);
    let started = std::time::Instant::now();
    let res = super::install::run_bounded_command(
        cmd,
        "timeout-test",
        std::time::Duration::from_millis(200),
        |_| {},
    );
    assert!(matches!(res, Err(super::Error::InstallTimedOut(_))));
    assert!(
        started.elapsed() < std::time::Duration::from_secs(3),
        "timed-out command hung waiting on child pipes"
    );
}
