#![allow(clippy::unwrap_used)]
use super::*;
use std::fs;

#[cfg(unix)]
fn var<'a>(set: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<OsString> + 'a {
    |name| {
        set.iter()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| value.into())
    }
}

#[cfg(unix)]
#[test]
fn folders_are_found_by_moonframes_own_rule() {
    let home = [("HOME", "/home/me")];
    assert_eq!(
        window_file(var(&home)),
        Some("/home/me/.local/state/sheprd/window.json".into())
    );
    assert_eq!(
        user_folder(var(&home)),
        Some("/home/me/.config/sheprd".into())
    );
    let xdg = [
        ("HOME", "/home/me"),
        ("XDG_CONFIG_HOME", "/xdg/config"),
        ("XDG_STATE_HOME", "/xdg/state"),
    ];
    assert_eq!(
        window_file(var(&xdg)),
        Some("/xdg/state/sheprd/window.json".into())
    );
    assert_eq!(user_folder(var(&xdg)), Some("/xdg/config/sheprd".into()));
    // Moonframe ignores a relative one, as the specification says to.
    let relative = [("HOME", "/home/me"), ("XDG_STATE_HOME", "state")];
    assert_eq!(window_file(var(&relative)), window_file(var(&home)));
    // Windows sets none of them: nothing to carry the place to.
    assert_eq!(window_file(var(&[("USERPROFILE", "/users/me")])), None);
}

#[test]
fn only_a_copy_the_shell_is_built_from_is_worth_a_check() {
    let folder = tempfile::tempdir().unwrap();
    assert!(!shell_changed(folder.path()));
    // Every settings folder, and a mod costs only its own place.
    fs::write(folder.path().join("config-gpui.local.toml"), "").unwrap();
    fs::create_dir_all(folder.path().join("mods/status")).unwrap();
    assert!(!shell_changed(folder.path()));
    fs::write(folder.path().join("main.luau"), "").unwrap();
    assert!(shell_changed(folder.path()));
    fs::remove_file(folder.path().join("main.luau")).unwrap();
    fs::create_dir(folder.path().join("components")).unwrap();
    assert!(shell_changed(folder.path()));
}

/// What `sheprd --check` printed for each kind of broken copy.
#[test]
fn a_shell_that_cannot_be_drawn_is_told_from_one_the_shipped_file_replaces() {
    let draws_nothing = "shell: view: runtime error: shell:1: boom\nstack traceback:\n\t[C]: in ?\n\t[C]: in function 'error'\n\tshell:1: in function 'view'\n";
    assert_eq!(
        shell_problem(draws_nothing).as_deref(),
        Some("view: runtime error: shell:1: boom")
    );
    let component = "shell: syntax error: components/split-tree:1: Expected identifier when parsing variable name, got '='\nstack traceback:\n\t[C]: in ?\n\tshell:10: in function <shell:1>\n\nsplit-tree.luau: syntax error: components/split-tree:1\n";
    assert!(shell_problem(component).is_some());

    let shipped = "shell: /c/sheprd/main.luau: syntax error: shell:1: Expected identifier (showing /k/app/main.luau until it loads)\n";
    assert_eq!(shell_problem(shipped), None);
    let init = "shell: /c/sheprd/main.luau: init: runtime error: shell:1: x\nstack traceback:\n\t[C]: in ?\n\tshell:1: in function 'init' (showing /k/app/main.luau until it loads)\n";
    assert_eq!(shell_problem(init), None);
    // Another file's note says nothing of the shell.
    let both =
        format!("{draws_nothing}status: /c/x.luau: bad (showing /k/x.luau until it loads)\n");
    assert!(shell_problem(&both).is_some());
    assert_eq!(shell_problem("status: view: runtime error: m\n"), None);
    assert_eq!(shell_problem(""), None);
}

#[cfg(unix)]
#[test]
fn a_check_that_never_ends_holds_the_launch_no_longer_than_its_wait() {
    let start = |script: &str| {
        sheprd_client::new_command("/bin/sh")
            .args(["-c", script])
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    };
    let said = finish(start("echo 'shell: no' >&2"), Duration::from_secs(20)).unwrap();
    assert_eq!(said.as_deref(), Some("shell: no\n"));
    let asked = Instant::now();
    let stuck = finish(start("exec sleep 30"), Duration::from_millis(50)).unwrap();
    assert_eq!(stuck, None);
    assert!(asked.elapsed() < Duration::from_secs(20));
}
