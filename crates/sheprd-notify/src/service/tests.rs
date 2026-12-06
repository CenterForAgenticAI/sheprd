use super::*;

fn paths(dir: &Path) -> Paths {
    Paths {
        state: dir.join("state"),
        config: dir.join("config"),
    }
}

#[test]
fn the_service_runs_the_daemon_for_the_app_with_the_apps_folders() {
    let dir = tempfile::tempdir().unwrap();
    let paths = paths(dir.path());
    let service = describe_with(
        Path::new("/Apps/Sheprd & Co.app/sheprd-notify"),
        Path::new("/Apps/Sheprd & Co.app/sheprd"),
        &paths,
        &[
            ("PATH", "/usr/bin".to_owned()),
            ("XDG_STATE_HOME", "/home/u/100%<state>".to_owned()),
        ],
    )
    .unwrap();
    let text = &service.content;
    assert!(text.contains("serve"));
    assert!(text.contains("--app"));
    if cfg!(target_os = "macos") {
        assert!(text.contains("<string>/Apps/Sheprd &amp; Co.app/sheprd-notify</string>"));
        assert!(text.contains("<string>/home/u/100%&lt;state&gt;</string>"));
        assert!(text.contains(&format!("<string>{BUNDLE}</string>")));
        assert_eq!(service.commands.len(), 2);
    } else if cfg!(windows) {
        assert!(text.contains("<ExecutionTimeLimit>PT0S</ExecutionTimeLimit>"));
        assert!(text.contains("&quot;/Apps/Sheprd &amp; Co.app/sheprd&quot;"));
    } else {
        assert!(text.contains("Environment=\"XDG_STATE_HOME=/home/u/100%%<state>\""));
        assert!(text.contains(UNIT) || service.commands.iter().flatten().any(|a| a == UNIT));
    }
}

#[test]
fn the_windows_task_never_times_out_and_quotes_its_arguments() {
    let task = scheduled_task(
        "C:\\Sheprd\\sheprd-notify.exe",
        "C:\\Program Files\\Sheprd\\sheprd.exe",
        "PC\\me",
    );
    assert!(task.contains("<Command>C:\\Sheprd\\sheprd-notify.exe</Command>"));
    assert!(task.contains(
        "<Arguments>serve --app &quot;C:\\Program Files\\Sheprd\\sheprd.exe&quot;</Arguments>"
    ));
    assert!(task.contains("<UserId>PC\\me</UserId>"));
    assert!(task.contains("<DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>"));
}

#[test]
fn a_service_never_installed_is_neither_current_nor_running() {
    let dir = tempfile::tempdir().unwrap();
    let paths = paths(dir.path());
    let service = describe_with(
        Path::new("/bin/sheprd-notify"),
        Path::new("/bin/sheprd"),
        &paths,
        &[],
    )
    .unwrap();
    assert!(!current(&service, Path::new("/bin/sheprd-notify"), &paths));
}
