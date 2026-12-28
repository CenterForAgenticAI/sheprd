use super::*;
use crate::config::preferences::Preference;

#[test]
fn agents_may_ask_by_default_and_no_host_is_allowed() -> anyhow::Result<()> {
    for config in [Config::default(), Config::parse(DEFAULT_CONFIG)?] {
        assert!(config.teleport.auto_moves);
        assert!(!config.teleport.allows("local") && !config.teleport.answered("local"));
    }
    // Turning them off lasts, and says nothing about a host.
    let config = Config::parse("[teleport]\nauto_moves = false\n")?;
    assert!(!config.teleport.auto_moves && !config.teleport.answered("local"));
    Ok(())
}

/// It was allowed when no ignored file went along.
#[test]
fn a_host_listed_under_the_first_name_is_asked_about_again() -> anyhow::Result<()> {
    for switch in ["", "auto_moves = true\n"] {
        let config = Config::parse(&format!(
            "[teleport]\n{switch}auto_move_hosts = [\"ssh:a\"]\n"
        ))?;
        assert!(config.teleport.auto_moves && !config.teleport.answered("ssh:a"));
    }
    Ok(())
}

#[test]
fn a_host_in_both_lists_is_refused() -> anyhow::Result<()> {
    let config = Config::parse(
        "[teleport]\nauto_move_allowed_hosts = [\"ssh:a\"]\nauto_move_refused_hosts = [\"ssh:a\"]\n",
    )?;
    assert!(config.teleport.refuses("ssh:a") && !config.teleport.allows("ssh:a"));
    Ok(())
}

#[test]
fn hosts_are_exact_ids_named_once() -> anyhow::Result<()> {
    let config = Config::parse(
        "[teleport]\nauto_move_allowed_hosts = [\"ssh:a\", \"\", \"ssh:a\", \"*\"]\n",
    )?;
    assert_eq!(config.teleport.auto_move_allowed_hosts, ["ssh:a", "*"]);
    assert!(config.teleport.allows("ssh:a"));
    // No wildcard, prefix, or empty name stands for a host.
    for id in ["ssh:b", "ssh:", "local", ""] {
        assert!(!config.teleport.allows(id), "{id:?}");
    }
    Ok(())
}

#[test]
fn an_answer_is_saved_for_its_host_alone() -> anyhow::Result<()> {
    let temp = TempDirectory::new()?;
    let local = temp.0.join("config-gpui.local.toml");
    let saved = || Ok::<_, anyhow::Error>(Config::parse(&fs::read_to_string(&local)?)?.teleport);
    let answer = |id: &str, allowed, known: &TeleportConfig| {
        let edit = Preference::TeleportAutoMoveHost {
            id: id.into(),
            allowed,
            known: known.clone(),
        };
        Config::save_preference_path(edit, &local)
    };
    Config::save_preference_path(Preference::TeleportAutoMoves(true), &local)?;
    // A window that does not know of the first answer yet keeps it.
    let stale = TeleportConfig::default();
    answer("ssh:a", true, &stale)?;
    answer("ssh:b", false, &stale)?;
    let both = saved()?;
    assert!(both.auto_moves && both.allows("ssh:a") && both.refuses("ssh:b"));

    answer("ssh:a", false, &both)?;
    answer("ssh:b", true, &both)?;
    let turned = saved()?;
    assert_eq!(turned.auto_move_allowed_hosts, ["ssh:b"]);
    assert_eq!(turned.auto_move_refused_hosts, ["ssh:a"]);

    // What another file lists is not lost to a list that starts here.
    fs::write(&local, "")?;
    let mut elsewhere = TeleportConfig::default();
    elsewhere.answer("ssh:c", true);
    answer("ssh:a", true, &elsewhere)?;
    assert_eq!(saved()?.auto_move_allowed_hosts, ["ssh:c", "ssh:a"]);
    Ok(())
}

/// `sheprd config set` and `unset` reach the file through these edits.
#[test]
fn an_edit_by_key_never_changes_what_only_the_person_grants() -> anyhow::Result<()> {
    let temp = TempDirectory::new()?;
    let local = temp.0.join("config-gpui.local.toml");
    let daemon = temp.0.join("absent.toml");
    let before = "[teleport]\nauto_moves = false\nauto_move_allowed_hosts = [\"ssh:a\"]\n";
    fs::write(&local, before)?;
    for (key, value) in [
        ("teleport.auto_moves", "true"),
        ("teleport.auto_move_allowed_hosts", "[\"local\"]"),
        ("teleport.auto_move_refused_hosts", "[]"),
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
