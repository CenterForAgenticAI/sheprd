//! What only the person may grant, asked for by command. An agent's own
//! variables, or their absence, change nothing.
use super::*;

#[test]
fn no_caller_grants_automatic_moves_by_command() {
    warm_up();
    let home = tempfile::tempdir().unwrap();
    let config = home.path().join("config");
    std::fs::create_dir_all(config.join("sheprd")).unwrap();
    let local = config.join("sheprd/config-gpui.local.toml");
    let before = "[teleport]\nauto_moves = false\n";
    std::fs::write(&local, before).unwrap();
    let run = |args: &[&str], caller: Option<&str>| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_sheprd"));
        for name in CALLER_VARIABLES {
            command.env_remove(name);
        }
        if let Some(name) = caller {
            command.env(name, "w1:p1");
        }
        let child = command
            .env("HOME", home.path())
            .env("APPDATA", &config)
            .env("XDG_CONFIG_HOME", &config)
            .env("XDG_STATE_HOME", home.path().join("state"))
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        wait(child, args, COMMAND_LIMIT)
    };
    for caller in [None, Some("HERDR_PANE_ID"), Some("HC_TERMINAL_ID")] {
        for args in [
            &["config", "set", "teleport.auto_moves", "true"][..],
            &[
                "config",
                "set",
                "teleport.auto_move_allowed_hosts",
                "[\"local\"]",
            ],
            &["config", "set", "teleport.auto_move_refused_hosts", "[]"],
            &["config", "set", "teleport", "{ auto_moves = true }"],
            &["config", "unset", "teleport.auto_moves"],
        ] {
            let output = run(args, caller);
            assert!(!output.status.success(), "{args:?}: {output:?}");
            let error = String::from_utf8_lossy(&output.stderr);
            assert!(error.contains("Automatic moves"), "{args:?}: {error}");
        }
        assert_eq!(std::fs::read_to_string(&local).unwrap(), before);
    }
    // Reading it is fine, and other settings are still set this way.
    let read = run(&["config", "get", "teleport.auto_moves"], None);
    assert_eq!(String::from_utf8_lossy(&read.stdout).trim(), "false");
    assert!(
        run(&["config", "set", "auto_pull", "true"], None)
            .status
            .success()
    );
}
