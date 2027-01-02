use super::*;

#[test]
fn connect_takes_one_endpoint_id() {
    let id = "0123456789abcdef0123456789abcdef";
    assert_eq!(
        parse(args(&["connect", id])),
        Ok(Parsed::Connect(id.parse().unwrap()))
    );
    assert_eq!(parse(args(&["connect"])), Err(Error::MissingEndpoint));
    assert_eq!(
        parse(args(&["connect", "../etc"])),
        Err(Error::InvalidEndpoint("../etc".into()))
    );
    assert!(matches!(
        parse(args(&["connect", id, "extra"])),
        Err(Error::UnknownOption(_))
    ));
}

#[test]
fn agents_accepts_json_and_rejects_unknown_args() {
    assert_eq!(parse(args(&["agents"])), Ok(Parsed::Agents { json: false }));
    assert_eq!(
        parse(args(&["agents", "--json"])),
        Ok(Parsed::Agents { json: true })
    );
    assert_eq!(parse(args(&["agents", "--help"])), Ok(Parsed::Help));
    assert!(matches!(
        parse(args(&["agents", "x"])),
        Err(Error::UnknownOption(_))
    ));
}

#[test]
fn private_modes_reject_extra_arguments() {
    assert_eq!(parse(args(&["providers", "--json"])), Ok(Parsed::Providers));
    assert_eq!(parse(args(&["moltis-worker"])), Ok(Parsed::MoltisWorker));
    for invalid in [
        &["providers"][..],
        &["providers", "--json", "key"],
        &["moltis-worker", "moltis"],
    ] {
        assert!(parse(args(invalid)).is_err());
    }
}

#[test]
fn multiplex_takes_nothing_more() {
    assert_eq!(parse(args(&["multiplex"])), Ok(Parsed::Multiplex));
    assert!(matches!(
        parse(args(&["multiplex", "x"])),
        Err(Error::UnknownOption(_))
    ));
}
