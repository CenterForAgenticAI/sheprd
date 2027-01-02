use super::*;

#[test]
#[ignore = "requires an explicitly selected tmux executable"]
fn local_and_hosted_lifecycle() {
    let program = sandbox::daemon_binary();
    if std::env::var_os("SHEPRD_TMUX_TEST_CHILD").is_none() {
        let isolated = sandbox::Sandbox::new();
        let server = PrivateServer {
            sandbox: &isolated,
            program: &program,
        };
        let status = isolated
            .command(std::env::current_exe().unwrap(), "test.log")
            .args([
                "--ignored",
                "--exact",
                "tests::lifecycle::local_and_hosted_lifecycle",
                "--nocapture",
            ])
            .env("HERDR_TEST_BINARY", &program)
            .env("TMUX_TMPDIR", &isolated.dir)
            .env("SHEPRD_TMUX_TEST_CHILD", "1")
            .status()
            .unwrap();
        server.finish();
        assert!(
            status.success(),
            "{}",
            std::fs::read_to_string(isolated.dir.join("test.log")).unwrap()
        );
        return;
    }
    exercise(Tmux {
        program: program.clone(),
        ..Tmux::new(100)
    });
    // Exercise the remote command contract through a POSIX shell. Resolve
    // only the sandbox's explicitly selected tmux for this run.
    let bin = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(program, bin.path().join("tmux")).unwrap();
    exercise(Tmux::new(100).on_host(ShellHost(bin)));
}

struct ShellHost(tempfile::TempDir);

impl CommandHost for ShellHost {
    fn with_command(&self, script: &str, _persistent: bool, run: CommandTask<'_>) -> Result<()> {
        let mut command = sheprd_client::new_command("/bin/sh");
        command.env("PATH", format!("{}:/usr/bin:/bin", self.0.path().display()));
        command.args(["-c", script]);
        run(command.into())
    }
}

fn exercise(tmux: Tmux) {
    use sheprd_backend::{ClientPaneInputEvent, History, HistoryAnswer, Terminal};
    use std::time::Instant;
    let spawn = Spawn {
        argv: vec![
            "/bin/sh".into(),
            "-c".into(),
            r#"row=0
while [ "$row" -lt 40 ]; do
    printf 'history-row-%s\n' "$row"
    row=$((row + 1))
done
printf 'ready\n'
while read -r line; do
    case "$line" in
        enter) printf '\033[?1049h\033[Heditor-active';;
        leave) printf '\033[?1049l';;
        *) printf 'reply=%s\n' "$line";;
    esac
done"#
                .into(),
        ],
        cwd: std::env::current_dir().ok(),
        name: Some("session".into()),
        labels: BTreeMap::from([("test".into(), "value".into())]),
        ..Default::default()
    };
    let info = tmux.spawn(&spawn).unwrap();
    struct Cleanup<'a>(&'a Tmux, TerminalId);
    impl Drop for Cleanup<'_> {
        fn drop(&mut self) {
            let _ = self.0.kill(&self.1);
        }
    }
    let cleanup = Cleanup(&tmux, info.id.clone());
    assert_eq!(tmux.terminals().unwrap(), vec![info.clone()]);
    assert!(matches!(tmux.spawn(&spawn), Err(Error::NameTaken)));
    assert!(tmux.root_pid(&info.id).unwrap() > 0);
    tmux.report(
        &info.id,
        Some(&AgentReport {
            pid: std::process::id(),
            status: AgentStatus::Blocked,
            display: "Claude".into(),
            title: Some("a task".into()),
            endpoint: Some("chat".into()),
        }),
    )
    .unwrap();
    let reported = tmux.terminals().unwrap().pop().unwrap();
    assert_eq!(reported.agent, AgentStatus::Blocked);
    assert_eq!(reported.title.as_deref(), Some("a task"));
    assert_eq!(reported.labels[sheprd_chat_protocol::TOKEN], "chat");
    tmux.report(&info.id, None).unwrap();
    assert_eq!(tmux.terminals().unwrap(), vec![info.clone()]);
    let size = Size::new(80, 24).unwrap();
    let wait = |view: &mut TmuxTerminal, needle: &str| {
        let deadline = Instant::now() + Duration::from_secs(4);
        loop {
            view.next(Duration::from_millis(20)).unwrap();
            let HistoryAnswer::Text(text) = view.history(&History::Text).unwrap() else {
                panic!("expected text");
            };
            if text.contains(needle) {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "screen missing {needle:?}: {text:?}"
            );
        }
    };
    let mut active = tmux.attach(&info.id, size, Role::Active).unwrap();
    wait(&mut active, "ready");
    let long_cmd = "wrapped-".to_owned() + &"x".repeat(95) + "-end";
    active
        .input(&ClientPaneInputEvent::TextCommit(format!("{long_cmd}\r")))
        .unwrap();
    wait(&mut active, &format!("reply={long_cmd}"));
    // Burst more than 64 input commands in a row without disconnecting.
    for ch in "hello".chars().chain(std::iter::repeat_n('!', 80)) {
        active
            .input(&ClientPaneInputEvent::TextCommit(ch.to_string()))
            .unwrap();
    }
    active
        .input(&ClientPaneInputEvent::TextCommit("\r".into()))
        .unwrap();
    let burst = format!("reply=hello{}", "!".repeat(80));
    wait(&mut active, &burst);
    drop(active);
    let mut observer = tmux.attach(&info.id, size, Role::Observer).unwrap();
    wait(&mut observer, &burst);
    wait(&mut observer, "history-row-0");
    // Reattaching must preserve soft wraps instead of inserting newlines.
    assert!(
        matches!(observer.history(&History::Text).unwrap(), HistoryAnswer::Text(t) if t.contains(&format!("reply={long_cmd}"))),
        "reattached screen split a wrapped line with a newline"
    );
    observer
        .input(&ClientPaneInputEvent::TextCommit("wrong\r".into()))
        .unwrap();
    observer.resize(Size::new(100, 40).unwrap()).unwrap();
    let mut active = tmux.attach(&info.id, size, Role::Active).unwrap();
    active
        .input(&ClientPaneInputEvent::TextCommit("again λ\r".into()))
        .unwrap();
    wait(&mut observer, "reply=again λ");
    assert!(
        matches!(observer.history(&History::Text).unwrap(),HistoryAnswer::Text(t) if !t.contains("wrong"))
    );
    active
        .input(&ClientPaneInputEvent::TextCommit("enter\r".into()))
        .unwrap();
    wait(&mut active, "editor-active");
    drop(observer);
    drop(active);
    let mut restored = tmux.attach(&info.id, size, Role::Active).unwrap();
    wait(&mut restored, "editor-active");
    restored
        .input(&ClientPaneInputEvent::TextCommit("leave\r".into()))
        .unwrap();
    wait(&mut restored, &burst);
    wait(&mut restored, "history-row-0");
    assert!(
        matches!(restored.history(&History::Text).unwrap(), HistoryAnswer::Text(t) if t.contains(&format!("reply={long_cmd}"))),
        "leaving alternate screen split a wrapped line with a newline"
    );
    drop(restored);
    one_shot_pane_ops(&tmux, &info.id);
    let quick = tmux
        .spawn(&Spawn {
            argv: vec![
                "/bin/sh".into(),
                "-c".into(),
                "printf script-done; exit 7".into(),
            ],
            ..Spawn::default()
        })
        .unwrap();
    let short = Cleanup(&tmux, quick.id.clone());
    let mut view = tmux.attach(&quick.id, size, Role::Active).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(code) = view
            .next(Duration::from_millis(50))
            .unwrap()
            .into_iter()
            .find_map(|update| match update {
                sheprd_backend::SurfaceUpdate::Ended(exit) => Some(exit.code),
                _ => None,
            })
        {
            assert_eq!(code, Some(7));
            break;
        }
        assert!(Instant::now() < deadline, "script exit was never reported");
    }
    assert!(
        matches!(view.history(&History::Text).unwrap(),HistoryAnswer::Text(text) if text.contains("script-done"))
    );
    drop(short);
    drop(cleanup);
    assert!(tmux.terminals().unwrap().is_empty());
    rebooted_shell(&tmux);
    stopped_server(&tmux);
}

/// The end `view` reports within a few seconds, or its error.
fn closed(view: &mut TmuxTerminal) -> Result<Option<sheprd_backend::Exit>> {
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        let ended = sheprd_backend::Terminal::next(view, Duration::from_millis(50))?
            .into_iter()
            .find_map(|update| match update {
                sheprd_backend::SurfaceUpdate::Ended(exit) => Some(exit),
                _ => None,
            });
        if ended.is_some() || std::time::Instant::now() > deadline {
            return Ok(ended);
        }
    }
}

/// A session that ends under a live server ends its view; a stopped server
/// is a loss, and the next attach reopens the shell on the same boot. The
/// ended view stays open throughout, as an app keeps it on screen: its
/// client must not hold the stopping server.
fn stopped_server(tmux: &Tmux) {
    use std::{thread, time::Instant};
    let folder = tempfile::tempdir().unwrap();
    let request = Spawn {
        cwd: Some(folder.path().canonicalize().unwrap()),
        ..Default::default()
    };
    let size = Size::new(80, 24).unwrap();
    let ended = tmux.spawn(&request).unwrap().id;
    let mut shown = tmux.attach(&ended, size, Role::Active).unwrap();
    let mut stop = tmux.command();
    stop.args(["kill-session", "-t", &Tmux::target(&ended).unwrap()]);
    tmux.run(stop).unwrap();
    assert!(closed(&mut shown).unwrap().is_some(), "an ended session");
    tmux.kill(&ended).unwrap();

    let id = tmux.spawn(&request).unwrap().id;
    let file = sheprd_chat_protocol::restore::restore_dir()
        .unwrap()
        .join("tmux")
        .join(format!("{id}.shell"));
    let stamped = |saved: String| {
        saved
            .lines()
            .next()
            .is_some_and(|stamp| stamp.contains(' '))
    };
    let deadline = Instant::now() + Duration::from_secs(5);
    while !std::fs::read_to_string(&file).is_ok_and(stamped) {
        assert!(Instant::now() < deadline, "shell did not stamp its server");
        thread::sleep(Duration::from_millis(20));
    }
    let mut view = tmux.attach(&id, size, Role::Active).unwrap();
    let mut stop = tmux.command();
    stop.args(["kill-server"]);
    tmux.run(stop).unwrap();
    // Another view or the phone service starts a new server before this
    // view reads its `%exit`; that server never had the session.
    let deadline = Instant::now() + Duration::from_secs(5);
    let other = loop {
        match tmux.spawn(&Spawn::default()) {
            Ok(other) => break other.id,
            Err(error) if Instant::now() < deadline => {
                eprintln!("new server deferred: {error}");
                thread::sleep(Duration::from_millis(50));
            }
            Err(error) => panic!("no new server: {error}"),
        }
    };
    assert!(
        matches!(closed(&mut view), Err(Error::ServerStopped)),
        "a stopped server is a loss, even with a new server on the socket"
    );
    tmux.kill(&other).unwrap();
    drop(view);
    // A server still stopping refuses the reopen; a view retries, and
    // nothing is stamped until the reopened pane starts.
    let deadline = Instant::now() + Duration::from_secs(5);
    let restored = loop {
        match tmux.attach(&id, size, Role::Active) {
            Ok(restored) => break restored,
            Err(error) if Instant::now() < deadline => {
                eprintln!("reopen deferred: {error}");
                thread::sleep(Duration::from_millis(50));
            }
            Err(error) => panic!("shell did not reopen: {error}"),
        }
    };
    let deadline = Instant::now() + Duration::from_secs(5);
    while !tmux
        .terminals()
        .unwrap()
        .iter()
        .any(|info| info.id == id && info.cwd == request.cwd)
    {
        assert!(
            Instant::now() < deadline,
            "shell did not reopen in its folder"
        );
        thread::sleep(Duration::from_millis(20));
    }
    drop(restored);
    drop(shown);
    tmux.kill(&id).unwrap();
    assert!(!file.exists());
}

/// Simulate the absent server and old boot stamp left by a cold boot. Only
/// the sandbox child's private state directory is used, including on the
/// CommandHost path. The actual reopen goes through the desktop's trait.
fn rebooted_shell(tmux: &Tmux) {
    use std::{fs, thread, time::Instant};
    let folder = tempfile::tempdir().unwrap();
    let request = Spawn {
        cwd: Some(folder.path().canonicalize().unwrap()),
        ..Default::default()
    };
    let id = tmux.spawn(&request).unwrap().id;
    let file = sheprd_chat_protocol::restore::restore_dir()
        .unwrap()
        .join("tmux")
        .join(format!("{id}.shell"));
    let deadline = Instant::now() + Duration::from_secs(5);
    while !file.is_file() {
        assert!(
            Instant::now() < deadline,
            "shell did not register for recovery"
        );
        thread::sleep(Duration::from_millis(20));
    }
    let mut stop = tmux.command();
    stop.args(["kill-session", "-t", &Tmux::target(&id).unwrap()]);
    tmux.run(stop).unwrap();
    let size = Size::new(80, 24).unwrap();
    assert!(tmux.attach(&id, size, Role::Active).is_err());
    let original = fs::read_to_string(&file).unwrap();
    let (_, recipe) = original.split_once('\n').unwrap();
    fs::write(&file, format!("previous-boot\n{recipe}")).unwrap();
    assert!(tmux.attach(&id, size, Role::Observer).is_err());
    let restored = tmux.attach(&id, size, Role::Active).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !tmux
        .terminals()
        .unwrap()
        .iter()
        .any(|info| info.id == id && info.cwd == request.cwd)
    {
        assert!(
            Instant::now() < deadline,
            "restored shell did not enter its saved folder"
        );
        thread::sleep(Duration::from_millis(20));
    }
    let pid = tmux.root_pid(&id).unwrap();
    drop(restored);
    drop(tmux.attach(&id, size, Role::Active).unwrap());
    assert_eq!(tmux.root_pid(&id).unwrap(), pid);
    tmux.kill(&id).unwrap();
    assert!(!file.exists());
}

/// What a view without a control client reads and types: a phone's.
fn one_shot_pane_ops(tmux: &Tmux, id: &TerminalId) {
    use std::time::Instant;
    let read = |capture: Capture, needle: &str| {
        let deadline = Instant::now() + Duration::from_secs(4);
        loop {
            let read = tmux.capture(id, capture, true).unwrap();
            if read.text.contains(needle) {
                return read;
            }
            assert!(
                Instant::now() < deadline,
                "capture missing {needle:?}: {read:?}"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    let screen = read(Capture::Screen { up: 0, since: None }, "reply=again λ");
    assert_eq!(screen.up, 0);
    assert!(screen.history > 0, "{screen:?}");
    assert!(screen.text.lines().count() <= 24, "{screen:?}");
    let top = read(
        Capture::Screen {
            up: usize::MAX,
            since: None,
        },
        "history-row-0",
    );
    assert_eq!(top.up, top.history);
    read(Capture::Recent { lines: 1000 }, "history-row-0");
    let plain = tmux
        .capture(id, Capture::Screen { up: 0, since: None }, false)
        .unwrap();
    assert!(plain.text.contains("reply=again λ") && !plain.text.contains('\u{1b}'));
    // A scrolled view stays on its lines as output pushes more into history.
    let anchored = tmux
        .capture(id, Capture::Screen { up: 3, since: None }, false)
        .unwrap();
    let keys = ["k", "e", "y", ";", "-", "-t", "Enter"].map(str::to_owned);
    tmux.send_keys(id, &keys).unwrap();
    read(Capture::Screen { up: 0, since: None }, "reply=key;--t");
    let moved = tmux
        .capture(
            id,
            Capture::Screen {
                up: 3,
                since: Some(anchored.history),
            },
            false,
        )
        .unwrap();
    assert!(moved.history > anchored.history, "{anchored:?} {moved:?}");
    assert_eq!(moved.up, 3 + moved.history - anchored.history);
    assert_eq!(moved.text, anchored.text);
    tmux.paste(id, "pasted λ; text;").unwrap();
    tmux.send_keys(id, &["Enter".to_owned()]).unwrap();
    read(
        Capture::Screen { up: 0, since: None },
        "reply=pasted λ; text;",
    );
}

#[path = "../../../test-support/terminal_switch.rs"]
mod switch;

#[test]
#[ignore = "requires an explicitly selected tmux and 120 private PTYs"]
fn bench_terminal_switch() {
    let program = sandbox::daemon_binary();
    if std::env::var_os("SHEPRD_SWITCH_CHILD").is_none() {
        let isolated = sandbox::Sandbox::new();
        let server = PrivateServer {
            sandbox: &isolated,
            program: &program,
        };
        let status = isolated
            .command(std::env::current_exe().unwrap(), "test.log")
            .args([
                "--ignored",
                "--exact",
                "tests::lifecycle::bench_terminal_switch",
                "--nocapture",
            ])
            .env("HERDR_TEST_BINARY", &program)
            .env("TMUX_TMPDIR", &isolated.dir)
            .env("SHEPRD_SWITCH_CHILD", "1")
            .status()
            .unwrap();
        server.finish();
        eprintln!(
            "{}",
            std::fs::read_to_string(isolated.dir.join("test.log")).unwrap()
        );
        assert!(status.success());
        return;
    }
    let dir = std::env::current_dir().unwrap();
    assert_eq!(
        std::env::var_os("TMUX_TMPDIR").as_deref(),
        Some(dir.as_os_str())
    );
    switch::run(
        Tmux {
            program,
            ..Tmux::new(10_000)
        },
        &dir,
    );
}

// Keep the guard in the parent so it also runs when the test child panics.
// Only address sockets in this freshly created sandbox, never a default
// socket resolved from the test runner's environment.
struct PrivateServer<'a> {
    sandbox: &'a sandbox::Sandbox,
    program: &'a std::path::Path,
}

impl PrivateServer<'_> {
    fn stop(&self) -> std::io::Result<()> {
        use std::os::unix::fs::FileTypeExt;
        for dir in std::fs::read_dir(&self.sandbox.dir)? {
            let dir = dir?;
            if !dir.file_type()?.is_dir()
                || !dir.file_name().as_encoded_bytes().starts_with(b"tmux-")
            {
                continue;
            }
            let socket = dir.path().join("sheprd");
            let meta = match std::fs::symlink_metadata(&socket) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                result => result?,
            };
            if !meta.file_type().is_socket() {
                continue;
            }
            let status = self
                .sandbox
                .command(self.program, "server-stop.log")
                .arg("-S")
                .arg(&socket)
                .arg("kill-server")
                .status()?;
            let end = std::time::Instant::now() + Duration::from_secs(5);
            // tmux can leave an unbound socket file behind after shutdown.
            loop {
                match std::os::unix::net::UnixStream::connect(&socket) {
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => break,
                    Err(e) if e.kind() == std::io::ErrorKind::ConnectionRefused => {
                        match std::fs::remove_file(&socket) {
                            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
                            _ => break,
                        }
                    }
                    Err(e) => return Err(e),
                    Ok(_) => {}
                }
                if !status.success() || std::time::Instant::now() >= end {
                    return Err(std::io::Error::other("private tmux server failed to stop"));
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        Ok(())
    }

    fn finish(self) {
        self.stop().unwrap();
    }
}

impl Drop for PrivateServer<'_> {
    fn drop(&mut self) {
        if let Err(error) = self.stop() {
            eprintln!("private tmux cleanup failed: {error}");
        }
    }
}

#[test]
#[ignore = "requires an explicitly selected tmux executable"]
fn interrupted_tmux_run_stops_its_server() {
    let isolated = sandbox::Sandbox::new();
    let program = sandbox::daemon_binary();
    let server = PrivateServer {
        sandbox: &isolated,
        program: &program,
    };
    let socket = isolated.dir.join("tmux-private").join("sheprd");
    std::fs::create_dir(socket.parent().unwrap()).unwrap();
    assert!(
        isolated
            .command(&program, "start.log")
            .arg("-S")
            .arg(&socket)
            .args(["-f", "/dev/null", "new-session", "-d", "sleep 60"])
            .status()
            .unwrap()
            .success()
    );
    assert!(socket.exists());
    drop(server);
    assert!(!socket.exists());
}
