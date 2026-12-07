#![allow(clippy::unwrap_used)]

use super::*;
use std::path::Path;

mod phone;
mod profiles;

#[test]
fn the_demo_environment_names_only_the_profile() {
    let profile = Profile::new(PathBuf::from("/state/demo/1"));
    for (name, value) in profile.environment() {
        let value = Path::new(&value);
        let inside = value.starts_with("/state/demo/1");
        let fixed = matches!(name, "HC_SESSION" | "PATH" | "SHELL");
        assert!(
            inside || fixed,
            "{name}={} leaves the profile",
            value.display()
        );
    }
    let names: Vec<_> = profile
        .environment()
        .iter()
        .map(|(name, _)| *name)
        .collect();
    for token in [
        "GH_TOKEN",
        "GITHUB_TOKEN",
        "ANTHROPIC_API_KEY",
        "OPENAI_API_KEY",
    ] {
        assert!(!names.contains(&token) && !profile::KEPT.contains(&token));
    }
    for display in ["DISPLAY", "XAUTHORITY", "WAYLAND_DISPLAY"] {
        assert!(profile::KEPT.contains(&display));
    }
}

#[test]
fn without_the_flag_nothing_happens() {
    let mut args = vec![OsString::from("--classic")];
    assert!(enter(&mut args).is_none());
    assert_eq!(args, [OsString::from("--classic")]);
}

#[test]
fn a_profile_whose_socket_is_elsewhere_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let profile = Profile::new(dir.path().to_owned());
    profile.create().unwrap();
    // This test process's HC_SOCKET is not the profile's.
    assert!(matches!(start(profile), Err(Error::Profile(_))));
    assert!(!active());
    assert_eq!(ui::height(), 0.);
    assert!(ui::banner().is_none());
}
