use sheprd_chat_protocol::{Mode, Modes};

use super::*;

fn settings() -> Settings {
    Settings {
        modes: Some(Modes {
            available: vec![Mode {
                description: None,
                id: "plan".to_owned(),
                name: "Plan".to_owned(),
            }],
            current: "plan".to_owned(),
        }),
        options: Vec::new(),
    }
}

#[test]
fn saved_settings_load_back_per_agent() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("settings");
    save(&dir, Agent::Codex, &settings()).unwrap();
    let known = load(&dir);
    assert_eq!(known.len(), 1);
    assert_eq!(known.get(&Agent::Codex), Some(&settings()));
    // Saving nothing forgets the agent's, and forgetting twice is fine.
    save(&dir, Agent::Codex, &Settings::default()).unwrap();
    assert!(!path(&dir, Agent::Codex).exists());
    save(&dir, Agent::Codex, &Settings::default()).unwrap();
    assert!(load(&dir).is_empty());
}

#[cfg(unix)]
#[test]
fn the_files_are_private() {
    use std::os::unix::fs::PermissionsExt;
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("settings");
    save(&dir, Agent::Claude, &settings()).unwrap();
    let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&dir), 0o700);
    assert_eq!(mode(&path(&dir, Agent::Claude)), 0o600);
}

#[test]
fn a_damaged_or_oversized_file_is_not_known() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    fs::write(path(dir, Agent::Claude), b"{not json").unwrap();
    fs::write(
        path(dir, Agent::Codex),
        vec![b' '; usize::try_from(MAX_FILE).unwrap() + 1],
    )
    .unwrap();
    assert!(load(dir).is_empty());
}

#[test]
fn inventory_pairs_installed_agents_with_cached_settings_and_picks() {
    use sheprd_chat_protocol::{OptionValue, Setting};

    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("settings");
    save(&dir, Agent::Claude, &settings()).unwrap();
    save(&dir, Agent::Codex, &settings()).unwrap();
    let picked = sheprd_chat_protocol::Settings {
        model: None,
        agent: "claude".to_owned(),
        mode: None,
        options: vec![Setting {
            id: "model".to_owned(),
            value: OptionValue::Choice {
                id: "opus".to_owned(),
            },
        }],
        auto_accept: false,
    };
    save_picked(&dir, Agent::Claude, &picked).unwrap();

    // Only Claude and Pi are installed; stale Codex settings are omitted.
    let report = inventory(vec![Agent::Claude, Agent::Pi], Some(&dir));
    assert_eq!(report.agent_list(), [Agent::Claude, Agent::Pi]);
    let claude = report.get(Agent::Claude).unwrap();
    assert_eq!(claude.modes, settings().modes);
    assert_eq!(claude.picked.as_ref(), Some(&picked));
    let pi = report.get(Agent::Pi).unwrap();
    assert_eq!(pi.modes, None);
    assert!(pi.options.is_empty());
    assert_eq!(pi.picked, None);
}
