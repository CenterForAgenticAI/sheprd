//! Run the embedded programs in two independent temporary directories. No
//! daemon, network, real checkout, GUI or VM is involved.
use super::*;
use sheprd_machine_broker_client::protocol::{MAX_REQUEST_BYTES, Request};
use sheprd_machine_protocol::Request as AgentRequest;
use std::{
    fs,
    os::unix::fs::{PermissionsExt as _, symlink},
    process::Output,
};

#[path = "../../../../test-support/executable.rs"]
#[expect(
    clippy::disallowed_methods,
    reason = "Unix-only fixture writer runs /bin/sh"
)]
mod executable;

fn git(dir: &Path, args: &[&str]) {
    let status = sheprd_client::new_command("/usr/bin/git")
        .current_dir(dir)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args(["-c", "user.name=Test", "-c", "user.email=test@localhost"])
        .args(args)
        .status()
        .unwrap();
    assert!(status.success());
}

fn guest(dir: &Path, argv: &[String]) -> Output {
    sheprd_client::new_command(&argv[0])
        .args(&argv[1..])
        .current_dir(dir)
        .output()
        .unwrap()
}

fn success(result: Output) -> String {
    assert!(
        result.status.success(),
        "{:?} {}",
        result.status,
        String::from_utf8_lossy(&result.stderr)
    );
    String::from_utf8(result.stdout).unwrap()
}

const TOKEN: &str = "0123456789abcdef0123456789abcdef";

fn upload(dir: &Path, tree: &[u8]) {
    fs::create_dir(dir.join("tmp")).unwrap();
    for (index, data) in tree.chunks(CHUNK).enumerate() {
        let offset = index * CHUNK;
        let last = offset + data.len() == tree.len();
        let argv = receive(TOKEN, offset, data, last);
        assert!(success(guest(dir, &argv)).is_empty());
        assert_eq!(dir.join("workspace").exists(), last);
    }
}

#[test]
fn packing_uses_the_supplied_host_tools_only() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let python = dir.join("host python");
    let git = dir.join("host git");
    // Invoke Apple's developer-tool launcher by its real name. A symlink
    // named "host python" can make it look for a tool with that name.
    executable::write(
        &python,
        "#!/bin/sh\n: > python-called\nexec /usr/bin/python3 \"$@\"\n",
        0o700,
    )
    .unwrap();
    // An empty index produces error 15. Invoking the system Git in this
    // non-repository instead would fail with error 12.
    executable::write(&git, "#!/bin/sh\n: > git-called\nexit 0\n", 0o700).unwrap();
    let Err(error) = snapshot::read_with(dir, &python, &git) else {
        panic!("an empty index must not produce a snapshot");
    };
    assert!(
        dir.join("python-called").is_file(),
        "Python wrapper did not run: {error}"
    );
    assert!(
        dir.join("git-called").is_file(),
        "Git wrapper did not run: {error}"
    );
    assert!(
        matches!(error, Error::Refused("no eligible tracked files to import")),
        "unexpected packing error: {error}"
    );
    assert_eq!(command("diff")[0], "/usr/bin/python3");
}

#[test]
fn compares_final_worktree_with_import_even_after_commits_and_host_edits() {
    let checkout = tempfile::tempdir().unwrap();
    let host = checkout.path();
    git(host, &["init", "-q"]);
    fs::write(host.join("note"), "original\n").unwrap();
    fs::write(host.join("remove"), "removed\n").unwrap();
    git(host, &["add", "."]);
    git(host, &["commit", "-qm", "host only"]);
    fs::write(host.join("note"), "staged\n").unwrap();
    fs::write(host.join("new file"), "new on host\n").unwrap();
    git(host, &["add", "."]);
    fs::write(host.join("note"), "unstaged\n").unwrap();
    fs::write(host.join("not tracked"), "stay local").unwrap();

    let vm = tempfile::tempdir().unwrap();
    let dir = vm.path();
    let tree = snapshot::read(host).unwrap();
    assert_eq!(tree.files, 3);
    upload(dir, &tree.data);
    let work = dir.join("workspace");
    assert_eq!(fs::read(work.join("note")).unwrap(), b"unstaged\n");
    assert!(!work.join("not tracked").exists());
    fs::write(host.join("note"), "changed later on host\n").unwrap();
    let review = || patch(&success(guest(dir, &command("diff")))).unwrap();
    assert!(review().is_empty());
    fs::write(work.join("new file"), "committed in guest\n").unwrap();
    git(&work, &["commit", "-qam", "guest"]);
    fs::write(work.join("added"), "staged in guest\n").unwrap();
    fs::write(work.join("note"), "intermediate\n").unwrap();
    git(&work, &["add", "."]);
    fs::write(work.join("note"), "final\n").unwrap();
    fs::remove_file(work.join("remove")).unwrap();
    fs::write(work.join("untracked"), "no\n").unwrap();
    let patch = review();
    for expected in [
        "-unstaged",
        "+final",
        "+staged in guest",
        "+committed in guest",
        "-removed",
    ] {
        assert!(patch.contains(expected), "{patch}");
    }
    for absent in ["untracked", "intermediate", "changed later on host"] {
        assert!(!patch.contains(absent), "{patch}");
    }
    let again = guest(dir, &receive(TOKEN, 0, &tree.data, true));
    assert_eq!(again.status.code(), Some(17));
    assert_eq!(review(), patch);
    assert_eq!(
        fs::read(host.join("note")).unwrap(),
        b"changed later on host\n"
    );
}

#[test]
fn excludes_sensitive_files_links_and_replaced_parent_and_preserves_binary_modes() {
    let checkout = tempfile::tempdir().unwrap();
    let host = checkout.path();
    git(host, &["init", "-q"]);
    fs::create_dir(host.join("src")).unwrap();
    fs::write(host.join("src/file"), "safe").unwrap();
    fs::write(host.join("regular"), "safe").unwrap();
    fs::write(host.join(".env.local"), "hidden").unwrap();
    fs::write(host.join("KEY.PEM"), "hidden").unwrap();
    fs::write(host.join("innocent"), "-----BEGIN OPENSSH PRIVATE KEY-----").unwrap();
    symlink("regular", host.join("link")).unwrap();
    let mut bytes = vec![0; CHUNK + 8192];
    getrandom::fill(&mut bytes).unwrap();
    fs::write(host.join("binary"), &bytes).unwrap();
    fs::set_permissions(host.join("binary"), fs::Permissions::from_mode(0o755)).unwrap();
    git(host, &["add", "."]);
    fs::rename(host.join("src"), host.join("moved")).unwrap();
    symlink("moved", host.join("src")).unwrap();
    fs::remove_file(host.join("regular")).unwrap();
    symlink("moved/file", host.join("regular")).unwrap();

    let vm = tempfile::tempdir().unwrap();
    let tree = snapshot::read(host).unwrap();
    assert_eq!((tree.files, tree.skipped), (1, 6));
    assert!(tree.data.len() > CHUNK);
    upload(vm.path(), &tree.data);
    let work = vm.path().join("workspace");
    assert_eq!(fs::read_dir(&work).unwrap().count(), 2); // binary and fresh .git
    assert_eq!(fs::read(work.join("binary")).unwrap(), bytes);
    assert_ne!(
        fs::metadata(work.join("binary"))
            .unwrap()
            .permissions()
            .mode()
            & 0o100,
        0
    );
    symlink("binary", work.join("another")).unwrap();
    git(&work, &["add", "another"]);
    let result = guest(vm.path(), &command("diff"));
    assert_eq!(result.status.code(), Some(16));
    assert!(result.stdout.is_empty());
    git(&work, &["reset", "-q", "--", "another"]);
    fs::write(work.join(".env"), "do not export").unwrap();
    git(&work, &["add", ".env"]);
    let result = guest(vm.path(), &command("diff"));
    assert_eq!(result.status.code(), Some(16));
    assert!(result.stdout.is_empty());
}

#[test]
fn rejects_unsafe_records_and_oversized_files() {
    let dir = tempfile::tempdir().unwrap();
    let mut argv = command("test");
    argv[3] = format!(
        "__name__ = 'test'\n{SCRIPT}\n{}",
        r#"
for path in (b'/etc/passwd', b'../outside', b'a//b', b'dir/./foo', b'a/.GIT/config',
             b'dir/../foo', b'dir\\file', b'foo\nbar', b'a/.ssh/key'):
    assert not allowed(path)
"#
    );
    success(guest(dir.path(), &argv));
    git(dir.path(), &["init", "-q"]);
    let file = fs::File::create(dir.path().join("large")).unwrap();
    git(dir.path(), &["add", "."]);
    file.set_len(16 * 1024 * 1024 + 1).unwrap();
    assert!(matches!(snapshot::read(dir.path()), Err(Error::Refused(_))));
}

#[test]
fn corrupt_or_out_of_order_upload_never_publishes_a_tree() {
    let vm = tempfile::tempdir().unwrap();
    let dir = vm.path();
    fs::create_dir(dir.join("tmp")).unwrap();
    success(guest(dir, &receive(TOKEN, 0, b"abc", false)));
    let mismatch = guest(dir, &receive(TOKEN, 4, b"xyz", true));
    assert_eq!(mismatch.status.code(), Some(13));
    let corrupt = guest(dir, &receive(TOKEN, 3, b"xyz", true));
    assert!(!corrupt.status.success());
    assert_eq!(fs::read_dir(dir).unwrap().count(), 1);
    assert_eq!(fs::read_dir(dir.join("tmp")).unwrap().count(), 0);
    assert_eq!(guest(dir, &command("diff")).status.code(), Some(18));
}

#[test]
fn bounded_frames_and_untrusted_output() {
    let argv = receive(TOKEN, 100_000_000, &vec![0; CHUNK], false);
    assert!(argv.iter().all(|arg| arg.len() < 128 * 1024));
    let request = Request::Agent {
        lease_id: LeaseId::new("a".repeat(128)),
        request: AgentRequest::Exec {
            argv,
            cwd: Some("/".into()),
            timeout_ms: 60_000,
        },
    };
    assert!(serde_json::to_vec(&request).unwrap().len() < MAX_REQUEST_BYTES);
    assert!(matches!(patch("???"), Err(Error::Invalid)));
    assert!(matches!(
        patch(&STANDARD.encode(vec![0; PATCH_LIMIT + 1])),
        Err(Error::Invalid)
    ));
    assert!(matches!(
        patch(&STANDARD.encode("\x1b]52;c;bad\x07")),
        Err(Error::Text)
    ));
    assert_eq!(patch(&STANDARD.encode("line\r\n")).unwrap(), "line\r\n");
}

#[test]
fn import_and_diff_keep_the_callers_socket_and_lease_and_refuse_partial_output() {
    use sheprd_machine_broker_client::protocol::{
        MAX_RESPONSE_BYTES, Reply, WireResponse, read_frame, write_frame,
    };
    use std::os::unix::net::UnixListener;

    let host = tempfile::tempdir().unwrap();
    git(host.path(), &["init", "-q"]);
    fs::write(host.path().join("tracked"), "before\n").unwrap();
    git(host.path(), &["add", "tracked"]);

    let socket = host.path().join("broker.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    let mut client = Client::connect(&socket).unwrap();
    let (stream, _) = listener.accept().unwrap();
    let lease = LeaseId::new("workspace-task");
    let server = std::thread::spawn(move || {
        for (operation, output, truncated) in [
            ("receive", "", false),
            ("diff", "+after\n", false),
            ("diff", "+partial\n", true),
        ] {
            let request: Request = read_frame(&stream, MAX_REQUEST_BYTES).unwrap();
            let Request::Agent {
                lease_id,
                request: AgentRequest::Exec { argv, cwd, .. },
            } = request
            else {
                panic!("expected a guest command on the existing lease")
            };
            assert_eq!(lease_id.as_str(), "workspace-task");
            assert_eq!(cwd.as_deref(), Some("/"));
            assert!(argv.starts_with(&command(operation)));
            let payload = serde_json::json!({
                "ok": true, "stdout": STANDARD.encode(output), "stderr": "",
                "truncated": truncated, "timed_out": false, "status": 0,
            });
            write_frame(
                &stream,
                &WireResponse::ok(Reply::Agent { payload }),
                MAX_RESPONSE_BYTES,
            )
            .unwrap();
        }
    });
    import(&mut client, &lease, pack(host.path()).unwrap()).unwrap();
    let missing = host.path().join("no-such-checkout");
    assert_eq!(diff(&mut client, &lease, &missing).unwrap(), "+after\n");
    assert!(matches!(
        diff(&mut client, &lease, &missing),
        Err(Error::Incomplete)
    ));
    server.join().unwrap();
}
