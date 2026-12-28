use super::*;
use crate::config::preferences::Preference;

#[test]
fn automatic_moves_are_off_and_name_no_host_by_default() -> anyhow::Result<()> {
    for config in [Config::default(), Config::parse(DEFAULT_CONFIG)?] {
        assert!(!config.teleport.auto_moves);
        assert!(config.teleport.auto_move_hosts.is_empty());
        assert!(!config.teleport.allows("local"));
    }
    // Turning moves on alone allows no host.
    let config = Config::parse("[teleport]\nauto_moves = true\n")?;
    assert!(config.teleport.auto_moves);
    assert!(!config.teleport.allows("local"));
    Ok(())
}

#[test]
fn hosts_are_exact_ids_named_once() -> anyhow::Result<()> {
    let config =
        Config::parse("[teleport]\nauto_move_hosts = [\"ssh:a\", \"\", \"ssh:a\", \"*\"]\n")?;
    assert_eq!(config.teleport.auto_move_hosts, ["ssh:a", "*"]);
    assert!(config.teleport.allows("ssh:a"));
    // No wildcard, prefix, or empty name stands for a host.
    for id in ["ssh:b", "ssh:", "local", ""] {
        assert!(!config.teleport.allows(id), "{id:?}");
    }
    Ok(())
}

#[test]
fn settings_saves_both_keys() -> anyhow::Result<()> {
    let temp = TempDirectory::new()?;
    let local = temp.0.join("config-gpui.local.toml");
    Config::save_preference_path(Preference::TeleportAutoMoves(true), &local)?;
    let hosts = TeleportConfig::default().hosts_with("ssh:a", true);
    Config::save_preference_path(Preference::TeleportAutoMoveHosts(hosts), &local)?;
    let saved = Config::parse(&fs::read_to_string(&local)?)?.teleport;
    assert!(saved.auto_moves && saved.allows("ssh:a"));

    let hosts = saved.hosts_with("ssh:a", false);
    Config::save_preference_path(Preference::TeleportAutoMoveHosts(hosts), &local)?;
    let saved = Config::parse(&fs::read_to_string(&local)?)?.teleport;
    assert!(saved.auto_moves && saved.auto_move_hosts.is_empty());
    Ok(())
}

/// `sheprd config set` and `unset` reach the file through these edits.
#[test]
fn an_edit_by_key_never_changes_what_only_the_person_grants() -> anyhow::Result<()> {
    let temp = TempDirectory::new()?;
    let local = temp.0.join("config-gpui.local.toml");
    let daemon = temp.0.join("absent.toml");
    let before = "[teleport]\nauto_moves = false\nauto_move_hosts = [\"ssh:a\"]\n";
    fs::write(&local, before)?;
    for (key, value) in [
        ("teleport.auto_moves", "true"),
        ("teleport.auto_move_hosts", "[\"local\"]"),
        ("teleport", "{ auto_moves = true }"),
        ("teleport.auto_moves.deeper", "true"),
    ] {
        for value in [Some(parse_value(value)), None] {
            let refused = Config::edit_key_at(&local, &daemon, key, value);
            assert!(
                matches!(
                    &refused,
                    Err(crate::Error::Settings(Error::PersonOnly { key: named })) if named == key
                ),
                "{key}: {refused:?}"
            );
        }
    }
    // Nor can another key's value smuggle the table in.
    let _ = Config::edit_key_at(
        &local,
        &daemon,
        "auto_pull",
        Some(parse_value("true\n[teleport]\nauto_moves = true")),
    );
    assert_eq!(fs::read_to_string(&local)?, before);
    // Other keys still save.
    assert!(Config::edit_key_at(
        &local,
        &daemon,
        "auto_pull",
        Some(parse_value("true"))
    )?);
    Ok(())
}
