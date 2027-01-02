//! A host can withdraw the built-in worker between launches.
#![cfg(unix)]

use std::{fs, os::unix::fs::PermissionsExt, path::Path, process::Command};

use sheprd_chat_protocol::{Agent, HostAgents};

fn helper(home: &Path, profile: &str, switch: Option<&str>) -> Command {
    let mut cmd = sheprd_client::new_command(env!("CARGO_BIN_EXE_sheprd-acp"));
    cmd.env_clear()
        .current_dir(home)
        .env("HOME", home)
        .env("PATH", home)
        .env("SHEPRD_PROVIDER_PROFILE", profile);
    if let Some(value) = switch {
        cmd.env("SHEPRD_DISABLE_MOLTIS", value);
    }
    cmd
}

#[test]
fn inventory_withdraws_only_moltis_and_restores_it_on_relaunch() -> anyhow::Result<()> {
    let home = tempfile::tempdir()?;
    let external = home.path().join("opencode");
    fs::write(&external, "#!/bin/sh\nexit 1\n")?;
    fs::set_permissions(&external, fs::Permissions::from_mode(0o700))?;
    for profile in ["simple", "sheprd"] {
        for switch in [None, Some("1"), Some("0"), None] {
            let available = cfg!(feature = "moltis") && switch != Some("1");
            let run = |args: &[&str]| -> anyhow::Result<_> {
                let output = helper(home.path(), profile, switch).args(args).output()?;
                assert!(output.status.success(), "{output:?}");
                Ok(output.stdout)
            };
            let text = String::from_utf8(run(&["agents"])?)?;
            let inventory = HostAgents::parse(&run(&["agents", "--json"])?)?;
            for (agent, expected) in [(Agent::Opencode, true), (Agent::Moltis, available)] {
                assert_eq!(text.lines().any(|line| line == agent.name()), expected);
                assert_eq!(inventory.agents.iter().any(|a| a.agent == agent), expected);
            }
        }
    }
    Ok(())
}

#[test]
fn disabled_host_refuses_new_and_resumed_work_before_reading_a_brief() -> anyhow::Result<()> {
    let home = tempfile::tempdir()?;
    let brief = home.path().join("brief");
    fs::write(&brief, "unsent draft")?;
    for args in [
        &["--headless", "--brief-file", "brief", "moltis"][..],
        &["--headless", "--resume", "saved", "moltis"],
        &["--headless", "--resume", "saved", "lumen"],
        &["--acp", "moltis"],
        &["providers", "--json"],
        &["moltis-worker"],
        #[cfg(feature = "moltis-local")]
        &["moltis-local-host"],
    ] {
        let output = helper(home.path(), "simple", None)
            .env("SHEPRD_DISABLE_LUMEN", "1")
            .args(args)
            .output()?;
        assert!(!output.status.success(), "{args:?}");
        assert!(output.stdout.is_empty(), "{args:?}");
        let stderr = String::from_utf8(output.stderr)?;
        let expected = if cfg!(feature = "moltis") {
            "disabled on this host"
        } else {
            "does not include Lumen"
        };
        assert!(stderr.contains(expected), "{args:?} {stderr}");
        assert!(!stderr.contains("unsent draft"));
    }
    assert_eq!(fs::read_to_string(brief)?, "unsent draft");
    Ok(())
}
