//! `relay-info`: prints the running daemon's public identity and relay info
//! for headless server bootstrapping.

use super::*;

#[test]
fn relay_info_parses_optional_state_dir() {
    assert_eq!(
        parse(args(&["relay-info"])).unwrap(),
        Invocation::RelayInfo { state_dir: None },
    );
    assert_eq!(
        parse(args(&["relay-info", "--state-dir", "/s"])).unwrap(),
        Invocation::RelayInfo {
            state_dir: Some(PathBuf::from("/s")),
        },
    );
    assert!(parse(args(&["relay-info", "--device", "d"])).is_err());
    assert!(USAGE.contains("relay-info [--state-dir DIR]"));
}
