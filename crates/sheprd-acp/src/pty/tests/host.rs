use std::ffi::OsString;

use crate::pty::host::{
    DEFAULT_COLS, DEFAULT_ROWS, default_unix_login_shell, default_windows_shell,
    generate_osc7577_token, normalize_dimensions, osc7577_token_is_valid, resolve_osc7577_token,
};

#[test]
fn osc7577_tokens_are_valid_unique_and_validated() {
    let a = generate_osc7577_token();
    let b = generate_osc7577_token();
    assert_ne!(a, b);
    assert!(osc7577_token_is_valid(&a));
    assert!(osc7577_token_is_valid(&b));
    assert!(!osc7577_token_is_valid("short"));
    assert!(!osc7577_token_is_valid("has spaces in token 0123456789"));

    assert_eq!(resolve_osc7577_token(Some(a.clone())), a);
    let fallback = resolve_osc7577_token(Some("bad".to_owned()));
    assert!(osc7577_token_is_valid(&fallback));
    assert_ne!(fallback, "bad");
}

#[test]
fn dimension_and_shell_defaults_are_well_behaved() {
    assert_eq!(normalize_dimensions(0, 0), (DEFAULT_COLS, DEFAULT_ROWS));
    assert_eq!(normalize_dimensions(132, 43), (132, 43));

    assert_eq!(
        default_unix_login_shell(Some(OsString::from("/bin/zsh"))),
        vec!["/bin/zsh", "-l"]
    );
    assert_eq!(
        default_unix_login_shell(Some(OsString::from("/bin/sh"))),
        vec!["/bin/sh"]
    );
    assert_eq!(default_unix_login_shell(None), vec!["/bin/sh"]);
    assert_eq!(default_windows_shell(None), vec!["cmd.exe"]);
    assert_eq!(
        default_windows_shell(Some(OsString::from(r"C:\Windows\System32\cmd.exe"))),
        vec![r"C:\Windows\System32\cmd.exe"]
    );
}

#[cfg(unix)]
#[test]
fn unix_pty_spawns_echoes_resizes_and_injects_osc7577_token() {
    use std::{
        io::Read,
        time::{Duration, Instant},
    };

    use crate::pty::host::{PtySpawnConfig, spawn};

    let tmp = tempfile::tempdir().unwrap();
    let mut host = spawn(PtySpawnConfig {
        // Without `session_helper` (inside the unit-test binary), pass `+m -s`
        // so POSIX `/bin/sh` disables job control instead of stopping with
        // SIGTTIN on the test runner's controlling terminal. Interactive shells
        // with full `setsid` + `TIOCSCTTY` are tested in `tests/pty_holder.rs`.
        argv: vec!["/bin/sh".to_owned(), "+m".to_owned(), "-s".to_owned()],
        cols: 90,
        cwd: tmp.path().to_path_buf(),
        env: vec![("CUSTOM_TEST_VAR".to_owned(), "hello_pty".to_owned())],
        rows: 30,
        ..PtySpawnConfig::default()
    })
    .unwrap();

    let token = host.osc7577_token().to_owned();
    assert!(osc7577_token_is_valid(&token));
    assert!(host.pid() > 0);
    assert!(host.foreground_process().is_some());

    let mut reader = host.try_clone_reader().unwrap();
    let (tx, rx) = crossbeam_channel::unbounded::<Vec<u8>>();
    let reader_thread = std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        loop {
            match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    let _ = tx.send(buf[..n].to_vec());
                }
            }
        }
    });

    host.resize(111, 37, 0, 0).unwrap();
    host.write_input(
        b"printf 'VAR=%s TOK=%s SIZE=' \"$CUSTOM_TEST_VAR\" \"$OSC7577_TOKEN\"; stty size; exit 7\n",
    )
    .unwrap();

    let mut collected = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(5);
    let expected_prefix = format!("VAR=hello_pty TOK={token} SIZE=37 111");
    while Instant::now() < deadline {
        if let Ok(chunk) = rx.recv_timeout(Duration::from_millis(100)) {
            collected.extend_from_slice(&chunk);
            let text = String::from_utf8_lossy(&collected);
            if text.contains(&expected_prefix) {
                break;
            }
        }
    }
    let text = String::from_utf8_lossy(&collected);
    assert!(
        text.contains(&expected_prefix),
        "expected `{expected_prefix}` in PTY output, got:\n{text}"
    );

    let exit_deadline = Instant::now() + Duration::from_secs(5);
    let exit = loop {
        if let Some(status) = host.try_wait_exit().unwrap() {
            break status;
        }
        assert!(Instant::now() < exit_deadline, "PTY child did not exit");
        std::thread::sleep(Duration::from_millis(20));
    };
    assert_eq!(exit.code, Some(7));
    drop(host);
    let _ = reader_thread.join();
}

#[cfg(unix)]
#[test]
fn unix_holder_launcher_defaults_only_an_inherited_dumb_term() {
    use std::io::Read;

    use sheprd_daemon::{boot::BootId, protocol::TerminalId};

    use crate::pty::{
        Error,
        client::{DetachedHolderSpec, spawn_detached_holder},
        host::{DEFAULT_TERM, PtySpawnConfig, spawn},
    };

    const TEST: &str = "unix_holder_launcher_defaults_only_an_inherited_dumb_term";
    let exe = std::env::current_exe().unwrap();
    // The unit-test binary cannot dispatch `pty-holder`. Run just the holder's
    // PTY spawn in a subprocess with the launcher's actual environment.
    if std::env::var_os("SHEPRD_TEST_HOLDER").as_deref() == Some(exe.as_os_str()) {
        let host = spawn(PtySpawnConfig {
            argv: vec!["/bin/sh".into(), "-c".into(), "printf %s \"$TERM\"".into()],
            cwd: std::env::current_dir().unwrap(),
            ..PtySpawnConfig::default()
        })
        .unwrap();
        let mut output = String::new();
        host.try_clone_reader()
            .unwrap()
            .read_to_string(&mut output)
            .unwrap();
        std::fs::write("result", output).unwrap();
        return;
    }

    // Never mutate the test runner's environment while other tests run.
    let Ok(expected) = std::env::var("SHEPRD_TEST_EXPECTED_TERM") else {
        for (term, expected) in [("screen", "screen"), ("dumb", DEFAULT_TERM)] {
            let status = sheprd_client::new_command(&exe)
                .args([TEST, "--nocapture"])
                .env("TERM", term)
                .env("SHEPRD_TEST_EXPECTED_TERM", expected)
                .status()
                .unwrap();
            assert!(status.success(), "inherited TERM={term}");
        }
        return;
    };

    for explicit in [false, true] {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let mut spec = DetachedHolderSpec::new(
            TerminalId::new("term").unwrap(),
            BootId::new("boot").unwrap(),
            dir.join("socket"),
            dir.join("scrollback"),
            dir.to_owned(),
        );
        spec.binary = Some("/bin/sh".into());
        std::fs::write(
            dir.join("pty-holder"),
            format!("exec \"$SHEPRD_TEST_HOLDER\" {TEST} > probe.log 2>&1\n"),
        )
        .unwrap();
        spec.env
            .push(("SHEPRD_TEST_HOLDER".into(), exe.to_str().unwrap().into()));
        if explicit {
            spec.env.push(("TERM".into(), "dumb".into()));
        }
        // The probe exits instead of announcing a live holder.
        let result = spawn_detached_holder(spec);
        assert!(
            matches!(result, Err(Error::HolderExitedEarly { status: Some(0) })),
            "{result:?}: {:?}",
            std::fs::read_to_string(dir.join("probe.log"))
        );
        let output = std::fs::read_to_string(dir.join("result")).unwrap();
        assert_eq!(
            output,
            if explicit { "dumb" } else { &expected },
            "explicit={explicit}"
        );
    }
}
