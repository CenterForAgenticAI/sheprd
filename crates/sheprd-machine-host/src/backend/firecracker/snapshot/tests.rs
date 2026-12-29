#![allow(clippy::unwrap_used)]
use super::*;
use crate::{Name, backend::firecracker::tools};
use sheprd_machine_protocol as wire;

fn execute(socket: &Path, command: &str) -> String {
    let stream = vsock::connect(socket).unwrap();
    let reply = wire::exchange(
        &stream,
        &wire::Request::Exec {
            argv: vec!["sh".into(), "-c".into(), command.into()],
            cwd: Some("/".into()),
            timeout_ms: 3000,
        },
    )
    .unwrap();
    let done: wire::Exec = wire::parse(&reply).unwrap();
    assert_eq!(done.status, Some(0), "{}", done.stderr);
    done.stdout
}

#[test]
#[ignore = "needs KVM and SHEPRD_TEST_FIRECRACKER_BASE with the pinned firecracker, kernel and base.img"]
fn restore_twice_from_one_clean_boot() {
    let base = fs::canonicalize(std::env::var_os("SHEPRD_TEST_FIRECRACKER_BASE").unwrap()).unwrap();
    let dir = tempfile::Builder::new()
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir()
        .unwrap();
    let program = dir.path().join("firecracker");
    fs::copy(base.join("firecracker"), &program).unwrap();
    let settings = Settings {
        cpus: 2,
        memory_gib: 2,
        ..Settings::default()
    };
    let mut boots = Vec::new();
    let mut cache = None;
    for name in ["one", "two", "one"] {
        let runtime = dir.path().join("run");
        fs::create_dir(&runtime).unwrap();
        let paths = RuntimePaths {
            agent_sock: runtime.join("agent.sock"),
            dir: runtime.clone(),
            qmp_sock: Default::default(),
            display_sock: Default::default(),
            swtpm_sock: Default::default(),
        };
        let disk = dir.path().join(name);
        if !disk.exists() {
            File::create_new(&disk).unwrap().set_len(16 << 30).unwrap();
        }
        let tools = runtime.join("tools.tar");
        tools::write(
            &tools,
            &Name::try_from(name.to_owned()).unwrap(),
            name.as_bytes(),
        )
        .unwrap();
        let disks = config::Disks {
            kernel: &base.join("kernel"),
            base: &base.join("base.img"),
            tools: &tools,
            own: &disk,
        };
        let before = Instant::now();
        let process = start(&program, &disks, &settings, &paths).unwrap();
        let socket = &paths.agent_sock;
        vsock::wait(socket, BOOT_TIMEOUT, || process.exited()).unwrap();
        eprintln!("boot took {:?}", before.elapsed());
        let memory = fs::metadata(dir.path().join("boot-template/memory"))
            .unwrap()
            .modified()
            .unwrap();
        assert_eq!(*cache.get_or_insert(memory), memory);
        assert!(!runtime.join("api.sock").exists());
        let output = execute(
            socket,
            "hostname; cat /etc/machine-id /proc/sys/kernel/random/boot_id; date +%s; cat /marker 2>/dev/null || echo empty; hostname >/marker; sync",
        );
        let fields: Vec<_> = output.lines().collect();
        assert_eq!(fields[0], name);
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();
        assert!(now.abs_diff(fields[3].parse().unwrap()) <= 1);
        assert_eq!(fields[4], if boots.len() == 2 { "one" } else { "empty" });
        boots.push((fields[1].to_owned(), fields[2].to_owned()));
        execute(socket, "/run/sheprd/stop");
        process.wait(Duration::from_secs(5));
    }
    assert_eq!(boots[0].0, boots[2].0);
    assert_ne!(boots[0].0, boots[1].0);
    assert_ne!(boots[0].1, boots[1].1);
    assert_ne!(boots[0].1, boots[2].1);
}

#[test]
fn only_a_complete_unchanged_template_matches() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700)).unwrap();
    for name in ["init.tar", "blank.img", "memory", "state"] {
        fs::write(dir.join(name), "placeholder").unwrap();
    }
    let key = Sha256::new_with_prefix(b"first");
    assert!(!matches_cache(dir, &key));
    publish(dir, &key).unwrap();
    assert!(matches_cache(dir, &key));
    assert!(!matches_cache(dir, &Sha256::new_with_prefix(b"other")));
    // Keep the original inode allocated. An unlink followed by a create
    // can reuse both the inode and ctime within one filesystem clock tick.
    let memory = dir.join("memory");
    fs::rename(&memory, dir.join("old-memory")).unwrap();
    assert!(!matches_cache(dir, &key));
    std::os::unix::fs::symlink(dir.join("state"), &memory).unwrap();
    assert!(!matches_cache(dir, &key));
    fs::remove_file(&memory).unwrap();
    fs::write(&memory, "placeholder").unwrap();
    fs::set_permissions(&memory, fs::Permissions::from_mode(0o600)).unwrap();
    assert!(
        signature(dir, &key).is_err(),
        "writable memory must be refused"
    );
    fs::set_permissions(&memory, fs::Permissions::from_mode(0o400)).unwrap();
    assert!(!matches_cache(dir, &key));
}

#[test]
fn cache_depends_on_resources_geometry_and_base_files() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let program = dir.join("firecracker");
    let blank = config::Disks {
        kernel: &dir.join("kernel"),
        base: &dir.join("base.img"),
        own: &dir.join("blank.img"),
        tools: &dir.join("init.tar"),
    };
    for path in [&program, blank.kernel, blank.base] {
        fs::write(path, "pinned").unwrap();
    }
    let key = |cpus, memory_gib, lengths| {
        let settings = Settings {
            cpus,
            memory_gib,
            ..Settings::default()
        };
        let text = config::template(&blank, &settings, Path::new("builder.sock")).unwrap();
        cache_key(&program, &blank, &text, lengths)
            .unwrap()
            .finalize()
    };
    let first = key(2, 2, [1024, 4096]);
    assert_eq!(first, key(2, 2, [1024, 4096]));
    assert_ne!(first, key(3, 2, [1024, 4096]));
    assert_ne!(first, key(2, 4, [1024, 4096]));
    assert_ne!(first, key(2, 2, [2048, 4096]));
    assert_ne!(first, key(2, 2, [1024, 8192]));
    fs::write(blank.base, "new image").unwrap();
    assert_ne!(first, key(2, 2, [1024, 4096]));
}

#[test]
fn builder_has_no_identity_agent_or_user_data() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let blank = config::Disks {
        kernel: &dir.join("kernel"),
        base: &dir.join("base.img"),
        own: &dir.join("blank.img"),
        tools: &dir.join("init.tar"),
    };
    placeholders(&blank, [65536, 4096]).unwrap();
    let mut tar = tar::Archive::new(File::open(blank.tools).unwrap());
    let mut entries = tar.entries().unwrap();
    let mut init = entries.next().unwrap().unwrap();
    assert_eq!(init.path().unwrap(), Path::new("init"));
    let mut content = Vec::new();
    init.read_to_end(&mut content).unwrap();
    assert_eq!(content, INIT);
    assert!(entries.next().is_none());
    assert_eq!(fs::read(blank.own).unwrap(), vec![0; 4096]);
    let template =
        config::template(&blank, &Settings::default(), Path::new("builder.sock")).unwrap();
    let config: serde_json::Value = serde_json::from_slice(&template).unwrap();
    assert!(
        config["boot-source"]["boot_args"]
            .as_str()
            .unwrap()
            .ends_with("exec /run/sheprd/init template\"")
    );
    assert_eq!(config["vsock"]["uds_path"], "builder.sock");
    assert!(config.get("network-interfaces").is_none());
}
