use super::{AppState, script};
use std::{
    fs,
    os::unix::{fs::PermissionsExt, net::UnixListener},
    path::Path,
};

/// A host with a fake app, `systemctl`, and `systemd-run`: the app runs once
/// `$HOME/up` exists, which the fake `systemd-run` makes.
struct Host {
    home: tempfile::TempDir,
}

impl Host {
    fn new() -> Self {
        let host = Self {
            home: tempfile::tempdir().unwrap(),
        };
        fs::create_dir(host.path().join("bin")).unwrap();
        host.program("sheprd", r#"[ -e "$HOME/up" ] || exit 3"#);
        host.program("systemctl", "echo WAYLAND_DISPLAY=wayland-9");
        host.program(
            "systemd-run",
            r#"printf '%s\n' "$@" >"$HOME/args"; : >"$HOME/up""#,
        );
        host
    }

    fn path(&self) -> &Path {
        self.home.path()
    }

    fn program(&self, name: &str, body: &str) {
        let path = self.path().join("bin").join(name);
        fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn desktop(&self) -> UnixListener {
        UnixListener::bind(self.path().join("wayland-9")).unwrap()
    }

    fn run(&self, start: bool) -> Option<AppState> {
        let app = self.path().join("bin/sheprd");
        let output = std::process::Command::new("/bin/sh")
            .args(["-c", &script(app.to_str(), start)])
            .env_clear()
            .env("HOME", self.path())
            .env(
                "PATH",
                format!("{}/bin:/usr/bin:/bin", self.path().display()),
            )
            .env("XDG_RUNTIME_DIR", self.path())
            .output()
            .unwrap();
        AppState::parse(&String::from_utf8_lossy(&output.stdout))
    }

    fn started(&self) -> bool {
        self.path().join("args").exists()
    }
}

#[test]
fn a_stopped_app_starts_in_its_own_unit_and_is_waited_for() {
    let host = Host::new();
    let _desktop = host.desktop();
    assert_eq!(host.run(false), Some(AppState::Stopped));
    assert!(!host.started(), "asking starts nothing");
    assert_eq!(host.run(true), Some(AppState::Running));
    let args = fs::read_to_string(host.path().join("args")).unwrap();
    assert!(args.contains("--property=KillMode=process"), "{args}");
}

#[test]
fn a_running_app_is_left_alone() {
    let host = Host::new();
    let _desktop = host.desktop();
    fs::write(host.path().join("up"), "").unwrap();
    assert_eq!(host.run(true), Some(AppState::Running));
    assert!(!host.started());
}

#[test]
fn without_a_desktop_nothing_starts() {
    let host = Host::new();
    assert_eq!(host.run(true), Some(AppState::NoDesktop));
    assert!(!host.started());
}

#[test]
fn a_host_without_the_app_says_so() {
    let host = Host::new();
    fs::remove_file(host.path().join("bin/sheprd")).unwrap();
    assert_eq!(host.run(true), Some(AppState::Missing));
}

#[test]
fn a_launch_that_fails_is_an_error() {
    let host = Host::new();
    let _desktop = host.desktop();
    host.program("systemd-run", "echo no bus >&2; exit 1");
    assert_eq!(host.run(true), None);
}
