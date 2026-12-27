use super::*;

#[test]
fn the_port_is_9464_unless_set() -> anyhow::Result<()> {
    assert_eq!(Config::default().prometheus.port.get(), 9464);
    assert_eq!(Config::parse("")?.prometheus.port.get(), 9464);
    let config = Config::parse("[prometheus]\nport = 9200")?;
    assert_eq!(config.prometheus.port.get(), 9200);
    // 0 would be a port nobody could find.
    assert!(Config::parse("[prometheus]\nport = 0").is_err());
    Ok(())
}
