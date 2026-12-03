use super::*;
use crate::config::{
    preferences::Preference,
    status_bar::{Detail, Edit},
};

#[test]
fn disk_space_is_off_by_default_and_parses() -> anyhow::Result<()> {
    for config in [Config::parse("")?, Config::parse(DEFAULT_CONFIG)?] {
        assert!(!config.show_disk_space);
        assert!(!config.show_sidebar_disk_space);
        assert!(!config.disk_shown());
        assert_eq!(config.status_bar.disk_detail, Detail::Detailed);
    }
    let config = Config::parse("show_disk_space = true\n[status_bar]\ndisk_detail = 'compact'\n")?;
    assert!(config.show_disk_space);
    assert!(!config.show_sidebar_disk_space);
    assert!(config.disk_shown());
    // Either switch alone enables sampling.
    let sidebar = Config::parse("show_sidebar_disk_space = true\n")?;
    assert!(sidebar.show_sidebar_disk_space && !sidebar.show_disk_space);
    assert!(sidebar.disk_shown());
    assert_eq!(config.status_bar.disk_detail, Detail::Compact);
    assert!(config.unknown_keys.is_empty(), "{:?}", config.unknown_keys);
    assert!(Config::parse("show_disk_space = 'yes'\n").is_err());
    assert!(Config::parse("[status_bar]\ndisk_detail = 'tiny'\n").is_err());
    Ok(())
}

#[test]
fn disk_edits_round_trip_through_the_overrides_file() -> anyhow::Result<()> {
    let temp = TempDirectory::new()?;
    let path = temp.0.join("local.toml");
    for preference in [
        Preference::ShowDiskSpace(true),
        Preference::ShowSidebarDiskSpace(true),
        Preference::StatusBar(Edit::DiskDetail(Detail::Compact)),
    ] {
        Config::save_preference_path(preference, &path)?;
    }
    let config = Config::parse(&fs::read_to_string(&path)?)?;
    assert!(config.show_disk_space && config.show_sidebar_disk_space);
    assert_eq!(config.status_bar.disk_detail, Detail::Compact);
    Config::save_preference_path(Preference::ShowDiskSpace(false), &path)?;
    assert!(!Config::parse(&fs::read_to_string(&path)?)?.show_disk_space);
    Ok(())
}
