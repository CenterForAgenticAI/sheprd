use super::*;
use sheprd_client::new_command;
use sheprd_machine_broker_client::protocol::{
    Reply, Request, WireResponse, read_frame, write_frame,
};
use std::os::{
    fd::OwnedFd,
    unix::{fs::PermissionsExt as _, net::UnixListener},
};

fn args(command: &str) -> Vec<String> {
    [
        "build-box",
        "/home/me/.local/state/sheprd/app/machine-broker.sock",
    ]
    .into_iter()
    .chain(command.split_whitespace())
    .map(str::to_owned)
    .collect()
}

#[test]
fn only_explicit_aliases_and_literal_unix_paths() {
    let config = b"# Host hidden\nHost *\n Host one build-box # hidden\nHost !one denied\n";
    assert!(configured("build-box", &config[..]).unwrap());
    for host in ["other", "hidden", "denied", "build"] {
        assert!(!configured(host, &config[..]).unwrap());
    }
    assert!(configured("box", io::repeat(b'x')).is_err());
    let mut input = args("list");
    for invalid in [
        "",
        "-oProxyCommand=sh",
        "a@b",
        "a:b",
        "a b",
        "name\n",
        "$(id)",
        "ssh://box",
    ] {
        input[0] = invalid.into();
        assert!(
            matches!(Remote::parse(&input), Err(Error::Host)),
            "{invalid:?}"
        );
    }
    let mut input = args("list");
    for invalid in [
        "",
        "/",
        "~/sock",
        "local",
        "/a:9090",
        "/a/../b",
        "//host",
        "/a\\b",
        "/%h",
        "/$(id)",
        "/a\nb",
        &format!("/{}", "s".repeat(103)),
    ] {
        input[1] = invalid.into();
        assert!(
            matches!(Remote::parse(&input), Err(Error::Socket)),
            "{invalid:?}"
        );
    }
}

#[test]
fn reject_local_actions_and_socket_overrides_before_connecting() {
    for command in [
        "network box public",
        "forward box 80",
        "credential box",
        "secrets box",
        "remote alias /sock list",
        "serve",
        "unknown",
        "list --socket /local",
        "new --socket=/local",
        "stop box --owner-id",
        "task box --tokens secret -- id",
        "task tpl ./repo extra -- id",
        "task tpl --",
        "run box",
        "run -- id",
        "run box --socket /local -- id",
        "delete box -- --socket /local",
    ] {
        assert!(Remote::parse(&args(command)).is_err(), "{command}");
    }
    for command in [
        "new",
        "stop box",
        "delete box",
        "template box clean",
        "clone clean box",
        "list --json",
        "templates",
        "import box .",
        "diff box",
        "task clean -- id",
        "task clean ./repo --json -- id",
        "run box -- id",
    ] {
        let input = args(command);
        let remote = Remote::parse(&input).unwrap();
        let forwarded = remote.forwarded("/private/socket");
        assert_eq!(forwarded[0], input[2]);
        assert_eq!(forwarded[1..3], ["--socket", "/private/socket"]);
        assert_eq!(forwarded[3..], input[3..]);
    }
}

#[test]
fn ssh_has_no_command_or_guest_arguments() {
    let mut input = args("task clean -- echo --socket /local -- --tokens");
    input.push("a b; $(uname)".into());
    let remote = Remote::parse(&input).unwrap();
    let local = "/tmp/private/broker.sock";
    assert_eq!(remote.forwarded(local)[3..], input[3..]);
    let ssh = remote.ssh(local);
    let argv: Vec<_> = ssh.get_args().map(|arg| arg.to_str().unwrap()).collect();
    assert_eq!(ssh.get_program(), "ssh");
    assert!(
        ssh.get_envs()
            .any(|(key, value)| key == "SSH_ASKPASS_REQUIRE" && value == Some("never".as_ref()))
    );
    for required in [
        "-N",
        "-T",
        "-a",
        "-x",
        "-oBatchMode=yes",
        "-oGSSAPIDelegateCredentials=no",
        "-oRemoteCommand=none",
        "-oPermitLocalCommand=no",
        "-oStrictHostKeyChecking=yes",
        "-oExitOnForwardFailure=yes",
        "-oControlPath=none",
        "-oForkAfterAuthentication=no",
    ] {
        assert!(argv.contains(&required), "{required}");
    }
    assert!(argv.ends_with(&["-L", &format!("{local}:{}", input[1]), "--", "build-box"]));
    assert!(!argv.contains(&"echo"));
    assert!(!argv.contains(&"/local"));
}

#[test]
fn startup_failures_leave_no_socket_directory() {
    for delay in [false, true] {
        let mut tunnel = Tunnel::private().unwrap();
        let dir = tunnel.dir.clone();
        assert_eq!(fs::metadata(&dir).unwrap().permissions().mode() & 0o077, 0);
        let result = if delay {
            tunnel.start(new_command("/bin/sleep").arg("10"), Duration::ZERO)
        } else {
            tunnel.start(
                new_command("/bin/sh").args(["-c", "exit 42"]),
                Duration::from_secs(2),
            )
        };
        if delay {
            assert!(matches!(result, Err(Error::Timeout)));
        } else {
            assert!(matches!(result, Err(Error::Exited(status)) if status.code() == Some(42)));
        }
        drop(tunnel);
        assert!(!fs::exists(dir).unwrap());
    }
}

#[test]
fn command_and_interrupt_both_tear_down_the_forward() {
    // Signal dispositions are process-wide. Isolate this case from all
    // other tests, including the broker's own shutdown tests.
    const CHILD: &str = "SHEPRD_TEST_REMOTE_INTERRUPT";
    if std::env::var_os(CHILD).is_none() {
        let status = new_command(std::env::current_exe().unwrap())
            .env_clear()
            .env(CHILD, "1")
            .args([
                "--exact",
                "sandbox::remote::tests::command_and_interrupt_both_tear_down_the_forward",
                "--nocapture",
            ])
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    let _guard = interrupt::Interrupt::catch().unwrap();
    for interrupt in [false, true] {
        let tunnel = Tunnel::private().unwrap();
        let dir = tunnel.dir.clone();
        let listener = UnixListener::bind(&tunnel.local).unwrap();
        let (done, finished) = std::sync::mpsc::channel::<()>();
        let broker = thread::spawn(move || {
            drop(listener.accept().unwrap()); // readiness probe
            let (stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            assert!(matches!(
                read_frame::<Request>(&stream, 1024).unwrap(),
                Request::ListMachines
            ));
            if interrupt {
                // SAFETY: only signal this isolated child, after its handler
                // is installed and while the CLI is blocked awaiting a reply.
                #[allow(unsafe_code)]
                unsafe {
                    libc::raise(libc::SIGTERM)
                };
                // Leave the broker read blocked until the supervisor returns.
                let _ = finished.recv_timeout(Duration::from_secs(2));
            } else {
                let reply = WireResponse::ok(Reply::Machines { machines: vec![] });
                write_frame(&stream, &reply, 1024).unwrap();
            }
        });
        // A sleeping child stands in for foreground ssh. EOF proves the
        // child closed its copy of stdin before execute returned.
        let (mut probe, stdin) = UnixStream::pair().unwrap();
        probe
            .set_read_timeout(Some(Duration::from_secs(1)))
            .unwrap();
        let mut mock = new_command("/bin/sleep");
        mock.arg("10").stdin(OwnedFd::from(stdin));
        let input = args("list");
        let code = execute(&Remote::parse(&input).unwrap(), tunnel, mock).unwrap();
        drop(done);
        broker.join().unwrap();
        assert_eq!(probe.read(&mut [0]).unwrap(), 0);
        assert!(!fs::exists(dir).unwrap());
        if interrupt {
            assert_eq!(code, ExitCode::from(128 + libc::SIGTERM as u8));
        } else {
            assert_eq!(code, ExitCode::SUCCESS);
        }
    }
}
