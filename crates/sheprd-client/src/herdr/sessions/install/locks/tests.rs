#![allow(clippy::unwrap_used)]
use super::*;

#[test]
fn lock_hooks_install_preserves_user_hooks_and_is_idempotent() {
    for (agent, env_key, filename) in [
        (AgentKind::Claude, "CLAUDE_CONFIG_DIR", "settings.json"),
        (AgentKind::Codex, "CODEX_HOME", "hooks.json"),
        (AgentKind::Opencode, "XDG_CONFIG_HOME", "opencode.json"),
    ] {
        let temp = tempfile::tempdir().unwrap();
        let custom = temp.path().join("custom ' home");
        let directory = if agent == AgentKind::Opencode {
            custom.join("opencode")
        } else {
            custom.clone()
        };
        std::fs::create_dir_all(&directory).unwrap();
        let original = json!({
            "unrelated": true,
            "plugin": ["existing-plugin"],
            "hooks": {
                "PreToolUse": [{"matcher": "Custom", "hooks": [{"type": "command", "command": "echo keep"}]}],
                "Stop": [{"hooks": [{"type": "command", "command": "echo keep-stop"}]}]
            }
        });
        let path = directory.join(filename);
        std::fs::write(&path, original.to_string()).unwrap();

        let env = |name: &str| (name == env_key).then(|| custom.as_os_str().to_owned());
        run_locks(agent, temp.path(), env).unwrap();
        let first = std::fs::read_to_string(&path).unwrap();
        let value: Value = serde_json::from_str(&first).unwrap();
        assert_eq!(value["unrelated"], true);
        if agent == AgentKind::Opencode {
            assert_eq!(value["plugin"][0], "existing-plugin");
            assert_eq!(value["plugin"].as_array().unwrap().len(), 2);
            assert!(directory.join("sheprd-file-locks/locks.mjs").exists());
        } else {
            assert_eq!(
                value["hooks"]["PreToolUse"][0],
                original["hooks"]["PreToolUse"][0]
            );
            assert_eq!(value["hooks"]["PreToolUse"].as_array().unwrap().len(), 2);
            assert_eq!(value["hooks"]["Stop"][0], original["hooks"]["Stop"][0]);
            assert_eq!(value["hooks"]["Stop"].as_array().unwrap().len(), 2);
            if agent == AgentKind::Claude {
                assert_eq!(value["hooks"]["SessionEnd"].as_array().unwrap().len(), 1);
            }
        }

        // Re-running is idempotent.
        run_locks(agent, temp.path(), env).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), first);
    }
}
