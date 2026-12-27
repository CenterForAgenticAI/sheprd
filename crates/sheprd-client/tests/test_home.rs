//! Exercise the process environment Cargo gives a real test executable.
use sheprd_client::local_path;
use std::{env, fs, path::PathBuf};

#[test]
fn cargo_tests_have_a_private_writable_profile() -> Result<(), Box<dyn std::error::Error>> {
    let home = local_path::home_dir().ok_or("missing test home")?;
    assert_eq!(
        home,
        PathBuf::from(env::var_os("SHEPRD_TEST_HOME").ok_or("missing runner")?)
    );
    assert!(home.is_absolute());
    let config = local_path::config_dir()?;
    let state = local_path::state_dir().ok_or("missing state directory")?;
    assert_eq!(config, home.join("config/sheprd"));
    assert!(state.starts_with(home.join("state")));
    for (key, name) in [
        ("XDG_DATA_HOME", "data"),
        ("XDG_CACHE_HOME", "cache"),
        ("XDG_RUNTIME_DIR", "runtime"),
    ] {
        assert_eq!(
            env::var_os(key).as_deref(),
            Some(home.join(name).as_os_str())
        );
    }
    for key in [
        "HERDR_CONFIG_PATH",
        "HERDR_AUTOMATE_HOME",
        "SHEPRD_DAEMON_STATE_DIR",
    ] {
        assert!(env::var_os(key).is_none(), "{key} escaped into the test");
    }

    for dir in [config, state, home.join("data")] {
        fs::create_dir_all(&dir)?;
        let file = dir.join("test-profile");
        fs::File::create_new(&file)?;
        fs::write(&file, "compact")?;
        assert_eq!(fs::read_to_string(file)?, "compact");
    }
    Ok(())
}
