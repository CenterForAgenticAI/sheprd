use super::*;
use std::{
    os::{fd::OwnedFd, unix::fs::PermissionsExt as _},
    process::Stdio,
};

fn words(s: &str) -> Vec<String> {
    s.split_whitespace().map(String::from).collect()
}

#[test]
fn explicit_scope_expiry_and_direct_command_are_required() {
    for args in [
        "box --ttl 30 -- /bin/true",
        "box --scoped-stdin -- /bin/true",
        "box --scoped-stdin --ttl 0 -- /bin/true",
        "box --scoped-stdin --ttl 301 -- /bin/true",
        "box --scoped-stdin --ttl 1 --ttl 2 -- /bin/true",
        "box --scoped-stdin --ttl 1 --token fake-value -- /bin/true",
        "box --scoped-stdin --ttl 1 -- cmd",
        "box --scoped-stdin --ttl 1",
        "../box --scoped-stdin --ttl 1 -- /bin/true",
    ] {
        assert!(matches!(parse(&words(args)), Err(Error::Usage)));
    }
    let args = words("box --scoped-stdin --ttl 300 --socket /s -- /bin/cmd --ttl 3");
    let invocation = parse(&args).unwrap();
    assert_eq!(invocation.options.socket.as_deref(), Some(Path::new("/s")));
    assert_eq!(invocation.ttl.as_secs(), 300);
    assert_eq!(invocation.command, words("/bin/cmd --ttl 3"));
}

fn pipe(data: &[u8]) -> File {
    let (read, mut write) = io::pipe().unwrap();
    write.write_all(data).unwrap();
    File::from(OwnedFd::from(read))
}

fn deadline() -> Instant {
    Instant::now() + HANDSHAKE
}

#[test]
fn token_is_one_bounded_line_and_errors_never_echo_it() {
    for input in [
        b"".as_slice(),
        b"\n",
        b"fake-value\nsecond",
        b"x y",
        b"\0",
        b"\xFF",
    ] {
        assert!(matches!(
            Token::read(pipe(input), deadline()),
            Err(Error::Input)
        ));
    }
    let mut bytes = vec![b'x'; MAX_TOKEN];
    bytes.push(b'\n');
    let token = Token::read(pipe(&bytes), deadline()).unwrap();
    assert_eq!(token.len, MAX_TOKEN + 2);
    bytes[MAX_TOKEN] = b'y';
    assert!(matches!(
        Token::read(pipe(&bytes), deadline()),
        Err(Error::Input)
    ));
    bytes.push(b'\n');
    assert!(matches!(
        Token::read(pipe(&bytes), deadline()),
        Err(Error::Input)
    ));
    let broker = ClientError::Io(io::Error::other("fake-value"));
    for error in [Error::Usage, Error::Input, Error::Broker(broker)] {
        assert!(!error.to_string().contains("fake-value"));
    }
}

#[test]
fn stalled_producer_cannot_hold_a_lease_indefinitely() {
    let (reader, _writer) = io::pipe().unwrap();
    let limit = Instant::now() + Duration::from_millis(20);
    let input = File::from(OwnedFd::from(reader));
    assert!(matches!(Token::read(input, limit), Err(Error::Expired)));
}

#[test]
fn reject_a_desktop_different_target_or_unsupported_guest() {
    let mut machine = MachineInfo {
        network: Default::default(),
        name: "box".into(),
        sandbox: false,
        guest_os: GuestOs::Linux,
        state: MachineState::Running,
        saved: false,
        ready: true,
        disk_bytes: 0,
        driver: None,
        watchers: 0,
        disposable: false,
        source_image: None,
        parked: None,
    };
    assert!(!supports(&machine, "box"));
    machine.sandbox = true;
    assert!(supports(&machine, "box"));
    assert!(!supports(&machine, "other"));
    machine.guest_os = GuestOs::Custom;
    assert!(!supports(&machine, "box"));
}

#[test]
fn only_the_active_driver_of_this_machine_can_deliver() {
    let id = LeaseId::new("test");
    let mut lease = LeaseInfo {
        network: Default::default(),
        lease_id: id.clone(),
        owner: person().unwrap(),
        role: LeaseRole::Driver,
        machine: "box".into(),
        disposable: false,
        source_image: None,
        expires_in_seconds: 20,
        paused_for_human: None,
    };
    validate(&lease, &id, "box").unwrap();
    assert!(validate(&lease, &id, "other").is_err());
    assert!(validate(&lease, &LeaseId::new("old"), "box").is_err());
    lease.role = LeaseRole::Watcher;
    assert!(validate(&lease, &id, "box").is_err());
    lease.role = LeaseRole::Driver;
    lease.paused_for_human = Some("waiting".into());
    assert!(validate(&lease, &id, "box").is_err());
    lease.paused_for_human = None;
    lease.expires_in_seconds = 0;
    assert!(validate(&lease, &id, "box").is_err());
}

fn runtime() -> (tempfile::TempDir, UnixListener, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
    let agent = dir.path().join("agent.sock");
    let listener = UnixListener::bind(&agent).unwrap();
    (dir, listener, agent)
}

#[test]
fn refuse_shared_runtime_and_symlink_to_another_guest() {
    let (dir, _agent, path) = runtime();
    let link = dir.path().join("other");
    std::os::unix::fs::symlink(&path, &link).unwrap();
    assert!(matches!(Channel::bind(&link), Err(Error::Unsupported)));
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o750)).unwrap();
    assert!(matches!(Channel::bind(&path), Err(Error::Unsupported)));
}

#[test]
fn wrong_receiver_or_lost_lease_gets_no_bytes_or_retry() {
    let (_dir, _agent, path) = runtime();
    for wrong_tag in [true, false] {
        let channel = Channel::bind(&path).unwrap();
        let endpoint = channel.path.clone();
        let mut guest = UnixStream::connect(&endpoint).unwrap();
        let tag = if wrong_tag {
            &[0; 32][..]
        } else {
            channel.tag.as_bytes()
        };
        guest.write_all(tag).unwrap();
        let error = channel
            .deliver(
                pipe(b"fake-value"),
                deadline(),
                || false,
                || Err(Error::Lease),
            )
            .unwrap_err();
        if wrong_tag {
            assert!(matches!(error, Error::Receiver));
        } else {
            assert!(matches!(error, Error::Lease));
        }
        assert_eq!(guest.read(&mut [0]).unwrap(), 0);
        assert!(!endpoint.exists());
    }
}

#[test]
fn guest_exec_gets_only_stdin_and_never_runs_without_final_lease_check() {
    let (_dir, _agent, path) = runtime();
    for revoke in [true, false] {
        let channel = Channel::bind(&path).unwrap();
        let command = [
            "/usr/bin/python3".to_owned(),
            "-ISB".into(),
            "-c".into(),
            r#"import os, sys
data = sys.stdin.buffer.read()
print(data)
print(data, file=sys.stderr)
assert len(data) == 10 and data.startswith(b'fake') and data.endswith(b'value')
assert data not in open('/proc/self/cmdline', 'rb').read()
assert data not in open('/proc/self/environ', 'rb').read()
sys.exit(42)"#
                .into(),
        ];
        let mut argv = channel.argv(&command);
        assert!(!argv.join(" ").contains("fake-value"));
        // Stand in for the Firecracker transport only, keeping the receiver,
        // pipe, exec, framing, and host lease gates intact.
        argv[3] = argv[3]
            .replace("socket.AF_VSOCK", "socket.AF_UNIX")
            .replace(
                "(socket.VMADDR_CID_HOST, int(port))",
                &format!("{:?}", channel.path),
            );
        let child = sheprd_client::new_command(&argv[0])
            .args(&argv[1..])
            .env_clear()
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut checks = 0;
        let result = channel.deliver(
            pipe(b"fake-value\n"),
            deadline(),
            || false,
            || {
                checks += 1;
                if checks == 2 && revoke {
                    Err(Error::Lease)
                } else {
                    Ok(())
                }
            },
        );
        let output = child.wait_with_output().unwrap();
        assert!(output.stdout.is_empty() && output.stderr.is_empty());
        if revoke {
            assert!(matches!(result, Err(Error::Lease)));
            assert_eq!(output.status.code(), Some(125));
        } else {
            result.unwrap();
            assert_eq!(output.status.code(), Some(42));
        }
    }
}
