use super::*;

/// Unset, recording follows the load display, so turning the display off
/// still stops sampling remote hosts; set, it stands on its own.
#[test]
fn record_capacity_follows_show_system_load_unless_set() -> anyhow::Result<()> {
    assert!(Config::default().record_capacity);
    assert!(Config::parse("")?.record_capacity);
    assert!(Config::parse(DEFAULT_CONFIG)?.record_capacity);
    assert!(!Config::parse("show_system_load = false")?.record_capacity);
    let kept = Config::parse("show_system_load = false\nrecord_capacity = true")?;
    assert!(kept.record_capacity && !kept.show_system_load);
    let off = Config::parse("record_capacity = false")?;
    assert!(!off.record_capacity && off.show_system_load);
    Ok(())
}
