use super::*;
use crate::config::edit::parse_value;

#[test]
fn window_layouts_default_to_the_finished_ones_and_are_set_from_the_cli() -> anyhow::Result<()> {
    for config in [
        Config::default(),
        Config::parse("")?,
        Config::parse(DEFAULT_CONFIG)?,
    ] {
        assert_eq!(config.window_layouts, WindowLayout::DEFAULT);
    }
    let temp = TempDirectory::new()?;
    let local = temp.0.join("config-gpui.local.toml");
    let daemon = temp.0.join("absent.toml");
    fs::write(&local, "")?;
    let key = "window_layouts";
    let value = parse_value(r#"["classic", "three-pane", "war-room"]"#);
    Config::edit_key_at(&local, &daemon, key, Some(value))?;
    let saved = fs::read_to_string(&local)?;
    // The list replaces the default one rather than adding to it.
    assert_eq!(
        Config::parse_layers([DEFAULT_CONFIG, &saved], &Daemon::default())?.window_layouts,
        [
            WindowLayout::Classic,
            WindowLayout::ThreePane,
            WindowLayout::WarRoom
        ]
    );
    let unknown = parse_value(r#"["classic", "no-such-layout"]"#);
    assert!(Config::edit_key_at(&local, &daemon, key, Some(unknown)).is_err());
    assert_eq!(fs::read_to_string(&local)?, saved);
    Ok(())
}

/// Every built-in layout of the Luau shell has a name here, so a config can
/// offer it, and every name here is a layout it draws.
#[test]
fn window_layouts_name_every_layout_the_shell_draws() -> anyhow::Result<()> {
    let shell = include_str!("../../../moonframe/app/main.luau");
    let table = shell
        .split_once("local LAYOUTS = {")
        .and_then(|(_, rest)| rest.split_once("\n}"))
        .map(|(table, _)| table)
        .ok_or_else(|| anyhow::anyhow!("the shell lists its layouts"))?;
    let drawn: Vec<_> = table
        .lines()
        .filter_map(|line| line.split_once("{ id = \"")?.1.split('"').next())
        .collect();
    assert_eq!(drawn.len(), 14);
    for id in drawn {
        let name = match id {
            "settled_stream" => "agent-view".into(),
            id => id.replace('_', "-"),
        };
        let config = Config::parse(&format!("window_layouts = [\"{name}\"]"))?;
        assert_eq!(config.window_layouts[0].id(), id);
    }
    Ok(())
}
