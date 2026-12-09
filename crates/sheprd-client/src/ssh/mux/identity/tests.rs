use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

const WAIT: Duration = Duration::from_secs(10);

fn sample(extra: &str) -> Vec<u8> {
    format!(
        "user penso\n\
hostname M4-Pro-4.taile9ca9.ts.net\n\
port 22\n\
identityfile ~/.ssh/id_ed25519_sk\n\
identitiesonly no\n\
securitykeyprovider internal\n\
forwardagent no\n\
userknownhostsfile /Users/penso/.ssh/known_hosts\n\
globalknownhostsfile /etc/ssh/ssh_known_hosts\n\
revokedhostkeys none\n\
{extra}"
    )
    .into_bytes()
}

#[test]
fn canonical_identity_merges_case_and_none_defaults() {
    let a = parse(
        &sample("proxycommand none\nproxyjump none\nhostkeyalias none\n"),
        "m4",
        HostKeys::Verify,
    )
    .unwrap();
    let b = parse(
        b"user penso\nhostname m4-pro-4.taile9ca9.ts.net\nport 22\nidentityfile ~/.ssh/id_ed25519_sk\nidentitiesonly NO\nsecuritykeyprovider internal\nforwardagent no\nuserknownhostsfile /Users/penso/.ssh/known_hosts\nglobalknownhostsfile /etc/ssh/ssh_known_hosts\n",
        "penso@m4-pro-4.taile9ca9.ts.net",
        HostKeys::Verify,
    )
    .unwrap();
    assert_eq!(a, b);
    assert_eq!(a.host, "m4-pro-4.taile9ca9.ts.net");
    assert_eq!(a.original_host, None);
}

#[test]
fn distinct_accounts_keys_proxies_revocations_and_host_key_policies_never_collide() {
    let base = parse(&sample(""), "box", HostKeys::Verify).unwrap();

    // Different account on the same host.
    let other_user = parse(
        &String::from_utf8(sample(""))
            .unwrap()
            .replace("user penso", "user deploy")
            .into_bytes(),
        "box",
        HostKeys::Verify,
    )
    .unwrap();
    assert_ne!(base, other_user);

    // Different key / identity file on the same host and account.
    let other_key = parse(
        &String::from_utf8(sample(""))
            .unwrap()
            .replace("id_ed25519_sk", "id_work_sk")
            .into_bytes(),
        "box",
        HostKeys::Verify,
    )
    .unwrap();
    assert_ne!(base, other_key);

    // Different IdentitiesOnly / IdentityAgent / CertificateFile / Proxy / Port / RevokedHostKeys.
    let identities_only = parse(
        &String::from_utf8(sample(""))
            .unwrap()
            .replace("identitiesonly no", "identitiesonly yes")
            .into_bytes(),
        "box",
        HostKeys::Verify,
    )
    .unwrap();
    assert_ne!(base, identities_only);

    let no_agent = parse(&sample("identityagent none\n"), "box", HostKeys::Verify).unwrap();
    assert_ne!(base, no_agent);

    let with_cert = parse(
        &sample("certificatefile ~/.ssh/id-cert.pub\n"),
        "box",
        HostKeys::Verify,
    )
    .unwrap();
    assert_ne!(base, with_cert);

    let via_jump = parse(&sample("proxyjump bastion\n"), "box", HostKeys::Verify).unwrap();
    assert_ne!(base, via_jump);

    let via_proxy = parse(&sample("proxycommand nc %h %p\n"), "box", HostKeys::Verify).unwrap();
    assert_ne!(base, via_proxy);

    let other_port = parse(
        &String::from_utf8(sample(""))
            .unwrap()
            .replace("port 22", "port 2222")
            .into_bytes(),
        "box",
        HostKeys::Verify,
    )
    .unwrap();
    assert_ne!(base, other_port);

    let revoked = parse(
        &String::from_utf8(sample(""))
            .unwrap()
            .replace(
                "revokedhostkeys none",
                "revokedhostkeys ~/.ssh/revoked_keys",
            )
            .into_bytes(),
        "box",
        HostKeys::Verify,
    )
    .unwrap();
    assert_ne!(base, revoked);

    // Unverified host-key policy must stay strictly isolated from verified.
    let skip_keys = parse(&sample(""), "box", HostKeys::Skip).unwrap();
    assert_ne!(base, skip_keys);

    // Path-valued options stay case-sensitive even if named like booleans.
    let key_upper = parse(
        &String::from_utf8(sample(""))
            .unwrap()
            .replace("~/.ssh/id_ed25519_sk", "TRUE")
            .into_bytes(),
        "box",
        HostKeys::Verify,
    )
    .unwrap();
    let key_lower = parse(
        &String::from_utf8(sample(""))
            .unwrap()
            .replace("~/.ssh/id_ed25519_sk", "true")
            .into_bytes(),
        "box",
        HostKeys::Verify,
    )
    .unwrap();
    assert_ne!(key_upper, key_lower);

    let agent_upper = parse(&sample("identityagent YES\n"), "box", HostKeys::Verify).unwrap();
    let agent_lower = parse(&sample("identityagent yes\n"), "box", HostKeys::Verify).unwrap();
    assert_ne!(agent_upper, agent_lower);
}

#[test]
fn real_ssh_config_aliases_share_when_identical_and_isolate_when_different() {
    let dir = std::env::temp_dir().join(format!("herdr-mux-id-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let config = dir.join("ssh_config");
    std::fs::write(
        &config,
        "\
Host same-a
    HostName m4-pro-4.example.invalid
    User alice
    Port 2222
    IdentityFile ~/.ssh/id_sk_a
    IdentitiesOnly yes

Host same-b
    HostName M4-PRO-4.example.invalid
    User alice
    Port 2222
    IdentityFile ~/.ssh/id_sk_a
    IdentitiesOnly yes

Host diff-user
    HostName m4-pro-4.example.invalid
    User bob
    Port 2222
    IdentityFile ~/.ssh/id_sk_a
    IdentitiesOnly yes

Host diff-key
    HostName m4-pro-4.example.invalid
    User alice
    Port 2222
    IdentityFile ~/.ssh/id_sk_b
    IdentitiesOnly yes

Host revoked-a
    HostName m4-pro-4.example.invalid
    User alice
    Port 2222
    IdentityFile ~/.ssh/id_sk_a
    IdentitiesOnly yes
    RevokedHostKeys ~/.ssh/revoked_a

Host prod-db staging-db
    HostName jump.internal
    User alice
    ProxyCommand ssh jump.internal nc %n 22

Host key-token-a key-token-b
    HostName shared.internal
    User alice
    IdentityFile ~/.ssh/%n
    IdentitiesOnly yes

Host escaped-a escaped-b
    HostName shared.internal
    User alice
    IdentityFile ~/.ssh/literal-%%n
    IdentitiesOnly yes

Host hardened-crypto
    HostName m4-pro-4.example.invalid
    User alice
    Port 2222
    IdentityFile ~/.ssh/id_sk_a
    IdentitiesOnly yes
    KexAlgorithms curve25519-sha256
    Ciphers aes256-gcm@openssh.com
    MACs hmac-sha2-512-etm@openssh.com
    RequiredRSASize 4096
    GSSAPIDelegateCredentials yes
",
    )
    .unwrap();

    let resolve_alias = |alias: &str| {
        let output = crate::environment::command("ssh")
            .arg("-F")
            .arg(&config)
            .args(["-G", "--", alias])
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        parse(&output.stdout, alias, HostKeys::Verify).unwrap()
    };

    let same_a = resolve_alias("same-a");
    let same_b = resolve_alias("same-b");
    let diff_user = resolve_alias("diff-user");
    let diff_key = resolve_alias("diff-key");
    let revoked_a = resolve_alias("revoked-a");
    let prod_db = resolve_alias("prod-db");
    let staging_db = resolve_alias("staging-db");
    let key_token_a = resolve_alias("key-token-a");
    let key_token_b = resolve_alias("key-token-b");
    let escaped_a = resolve_alias("escaped-a");
    let escaped_b = resolve_alias("escaped-b");
    let hardened_crypto = resolve_alias("hardened-crypto");

    assert_eq!(same_a, same_b, "identical aliases must share one identity");
    assert_ne!(same_a, diff_user, "different users must stay isolated");
    assert_ne!(same_a, diff_key, "different keys must stay isolated");
    assert_ne!(diff_user, diff_key);
    assert_ne!(
        same_a, revoked_a,
        "different RevokedHostKeys policies must stay isolated"
    );
    assert_ne!(
        same_a, hardened_crypto,
        "pinned KexAlgorithms/Ciphers/MACs/RequiredRSASize/GSSAPIDelegateCredentials must stay isolated"
    );
    assert_ne!(
        prod_db, staging_db,
        "%n in ProxyCommand must isolate aliases targeting different hosts"
    );
    assert_ne!(
        key_token_a, key_token_b,
        "%n in IdentityFile must isolate aliases selecting different keys"
    );
    assert_eq!(
        escaped_a, escaped_b,
        "escaped %%n is literal and still shares one identity"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn user_control_path_detection_tracks_configured_paths() {
    let absent = parse(&sample(""), "box", HostKeys::Verify).unwrap();
    assert!(!absent.has_user_control_path);

    let none = parse(&sample("controlpath none\n"), "box", HostKeys::Verify).unwrap();
    assert!(!none.has_user_control_path);

    let configured = parse(
        &sample("controlpath ~/.ssh/cm-%C\n"),
        "box",
        HostKeys::Verify,
    )
    .unwrap();
    assert!(configured.has_user_control_path);
}

#[test]
fn concurrent_identity_lookups_coalesce_to_one_ssh_g_invocation() {
    let dir = std::env::temp_dir().join(format!("herdr-mux-coalesce-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let log = dir.join("g.log");
    let program = dir.join("ssh");
    crate::test_executable::write(
        &program,
        format!(
            "#!/bin/sh\necho g >> '{}'\nsleep 0.1\nprintf 'user alice\\nhostname box.example\\nport 22\\n'\n",
            log.display()
        ),
        0o700,
    )
    .unwrap();
    let cache = Cache::default();
    let outcomes: Vec<ResolveOutcome> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..6)
            .map(|_| {
                scope.spawn(|| {
                    cache.get_or_resolve(
                        program.as_os_str(),
                        "box",
                        HostKeys::Verify,
                        Instant::now() + WAIT,
                        || false,
                    )
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    assert!(outcomes.iter().all(|o| o == &outcomes[0]));
    assert!(matches!(outcomes[0], ResolveOutcome::Key(Key::Resolved(_))));
    let runs = std::fs::read_to_string(&log).unwrap().lines().count();
    assert_eq!(runs, 1, "expected single-flight ssh -G coalescing");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn identity_lookup_honors_caller_cancellation_and_deadline() {
    let dir = std::env::temp_dir().join(format!("herdr-mux-cancel-id-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let program = dir.join("ssh");
    crate::test_executable::write(
        &program,
        "#!/bin/sh\nsleep 10\nprintf 'user alice\\nhostname box.example\\nport 22\\n'\n",
        0o700,
    )
    .unwrap();
    let cache = Cache::default();

    // Tight deadline bounds a cold ssh -G lookup without caching a fallback.
    let started = Instant::now();
    let timed_out = cache.get_or_resolve(
        program.as_os_str(),
        "slow-box",
        HostKeys::Verify,
        Instant::now() + Duration::from_millis(80),
        || false,
    );
    assert_eq!(timed_out, ResolveOutcome::Timeout);
    assert!(started.elapsed() < Duration::from_secs(2));

    // Concurrent waiter stops promptly on cancellation while another lookup runs.
    let cancel_first = AtomicBool::new(false);
    let cancel_waiter = AtomicBool::new(false);
    std::thread::scope(|scope| {
        let first = scope.spawn(|| {
            cache.get_or_resolve(
                program.as_os_str(),
                "slow-box",
                HostKeys::Verify,
                Instant::now() + WAIT,
                || cancel_first.load(Ordering::Acquire),
            )
        });
        std::thread::sleep(Duration::from_millis(50));
        let waiter_started = Instant::now();
        let waiter = scope.spawn(|| {
            cache.get_or_resolve(
                program.as_os_str(),
                "slow-box",
                HostKeys::Verify,
                Instant::now() + WAIT,
                || cancel_waiter.load(Ordering::Acquire),
            )
        });
        std::thread::sleep(Duration::from_millis(40));
        cancel_waiter.store(true, Ordering::Release);
        assert_eq!(waiter.join().unwrap(), ResolveOutcome::Cancelled);
        assert!(waiter_started.elapsed() < Duration::from_secs(2));
        cancel_first.store(true, Ordering::Release);
        assert_eq!(first.join().unwrap(), ResolveOutcome::Cancelled);
    });

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cache_invalidates_when_included_file_or_include_dir_changes() {
    let dir = std::env::temp_dir().join(format!("herdr-id-inc-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let cfg_dir = dir.join("cfg");
    let empty_dir = cfg_dir.join("empty.d");
    let conf_dir = cfg_dir.join("conf.d");
    std::fs::create_dir_all(&empty_dir).unwrap();
    std::fs::create_dir_all(&conf_dir).unwrap();

    let main_config = cfg_dir.join("ssh_config");
    std::fs::write(
        &main_config,
        format!(
            "Include {}/*\nInclude {}/*\n",
            empty_dir.display(),
            conf_dir.display()
        ),
    )
    .unwrap();

    let app_conf = conf_dir.join("50-app.conf");
    std::fs::write(
        &app_conf,
        "Host app\n    HostName old-box.example.invalid\n    User alice\n",
    )
    .unwrap();

    let log = dir.join("ssh.log");
    let wrapper = dir.join("ssh-wrapper");
    crate::test_executable::write(
        &wrapper,
        format!(
            "#!/bin/sh\necho run >> '{}'\nexec ssh -F '{}' \"$@\"\n",
            log.display(),
            main_config.display()
        ),
        0o700,
    )
    .unwrap();

    let cache = Cache::default();
    let resolve_host = || match cache.get_or_resolve(
        wrapper.as_os_str(),
        "app",
        HostKeys::Verify,
        Instant::now() + WAIT,
        || false,
    ) {
        ResolveOutcome::Key(Key::Resolved(identity)) => identity.host.clone(),
        other => panic!("expected resolved identity, got {other:?}"),
    };
    let runs = || std::fs::read_to_string(&log).unwrap().lines().count();

    // Cold resolve populates the cache; repeated lookup hits cache.
    assert_eq!(resolve_host(), "old-box.example.invalid");
    assert_eq!(runs(), 1);
    assert_eq!(resolve_host(), "old-box.example.invalid");
    assert_eq!(runs(), 1);

    // Editing an Include'd file (without touching the main config) invalidates.
    std::thread::sleep(Duration::from_millis(20));
    std::fs::write(
        &app_conf,
        "Host app\n    HostName new-box-updated.example.invalid\n    User alice\n",
    )
    .unwrap();
    assert_eq!(resolve_host(), "new-box-updated.example.invalid");
    assert_eq!(runs(), 2);

    // Adding a new file to an Include'd directory invalidates via parent dir stamp.
    std::thread::sleep(Duration::from_millis(20));
    std::fs::write(
        conf_dir.join("00-override.conf"),
        "Host app\n    HostName override-box.example.invalid\n    User alice\n",
    )
    .unwrap();
    assert_eq!(resolve_host(), "override-box.example.invalid");
    assert_eq!(runs(), 3);

    // Adding a file to an initially-empty Include directory invalidates too.
    std::thread::sleep(Duration::from_millis(20));
    std::fs::write(
        empty_dir.join("00-first.conf"),
        "Host app\n    HostName empty-dir-box.example.invalid\n    User alice\n",
    )
    .unwrap();
    assert_eq!(resolve_host(), "empty-dir-box.example.invalid");
    assert_eq!(runs(), 4);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn parse_debug_line_extracts_read_files_and_unmatched_include_dirs() {
    use std::path::PathBuf;

    let mut watched = stamp::WatchedPaths::default();
    let home = OsStr::new("/Users/alice");
    stamp::parse_debug_line(
        "debug1: Reading configuration data /etc/ssh/ssh_config",
        Some(home),
        &mut watched,
    );
    stamp::parse_debug_line(
        "debug1: Reading configuration data /Users/alice/my config/extra.conf",
        Some(home),
        &mut watched,
    );
    stamp::parse_debug_line(
        "debug1: /Users/alice/.ssh/config line 2: include ~/.ssh/empty.d/*.conf matched no files",
        Some(home),
        &mut watched,
    );
    stamp::parse_debug_line(
        "debug1: /etc/ssh/ssh_config line 5: include ssh_config.d/*.conf matched no files",
        Some(home),
        &mut watched,
    );

    assert!(watched.contains(&PathBuf::from("/etc/ssh/ssh_config")));
    assert!(watched.contains(&PathBuf::from("/etc/ssh")));
    assert!(watched.contains(&PathBuf::from("/Users/alice/my config/extra.conf")));
    assert!(watched.contains(&PathBuf::from("/Users/alice/my config")));
    assert!(watched.contains(&PathBuf::from("/Users/alice/.ssh/empty.d")));
    assert!(watched.contains(&PathBuf::from("/etc/ssh/ssh_config.d")));
}

#[test]
fn ssh_g_does_not_hang_when_helper_keeps_stderr_or_stdout_open() {
    let dir = std::env::temp_dir().join(format!("herdr-id-pipe-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    // Case 1: background helper inherits stderr (not stdout) and outlives ssh.
    let err_pid_file = dir.join("err.pid");
    let err_runs = dir.join("err.log");
    let err_ssh = dir.join("ssh-hold-stderr");
    crate::test_executable::write(
        &err_ssh,
        format!(
            "#!/bin/sh\n\
             echo run >> '{}'\n\
             sleep 10 >/dev/null &\n\
             echo $! >> '{}'\n\
             printf 'user alice\\nhostname box.example\\nport 22\\n'\n",
            err_runs.display(),
            err_pid_file.display()
        ),
        0o700,
    )
    .unwrap();

    let cache = Cache::default();
    let started = Instant::now();
    let first = cache.get_or_resolve(
        err_ssh.as_os_str(),
        "box",
        HostKeys::Verify,
        Instant::now() + WAIT,
        || false,
    );
    assert!(
        matches!(first, ResolveOutcome::Key(Key::Resolved(_))),
        "expected resolved identity even when helper holds stderr, got {first:?}"
    );
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "stderr held open by a helper must not hang ssh -v -G"
    );
    // Because stderr never reached EOF, the incomplete watch list must not be cached.
    let second = cache.get_or_resolve(
        err_ssh.as_os_str(),
        "box",
        HostKeys::Verify,
        Instant::now() + WAIT,
        || false,
    );
    assert_eq!(first, second);
    assert_eq!(
        std::fs::read_to_string(&err_runs).unwrap().lines().count(),
        2,
        "incomplete stderr watch list must stay uncached"
    );

    // Case 2: background helper inherits stdout and outlives ssh; tight deadline
    // and cancellation still bound the lookup without hanging.
    let out_pid_file = dir.join("out.pid");
    let out_ssh = dir.join("ssh-hold-stdout");
    crate::test_executable::write(
        &out_ssh,
        format!(
            "#!/bin/sh\n\
             sleep 10 &\n\
             echo $! >> '{}'\n\
             exit 0\n",
            out_pid_file.display()
        ),
        0o700,
    )
    .unwrap();

    let started = Instant::now();
    let timed_out = cache.get_or_resolve(
        out_ssh.as_os_str(),
        "box-out",
        HostKeys::Verify,
        Instant::now() + Duration::from_millis(80),
        || false,
    );
    assert_eq!(timed_out, ResolveOutcome::Timeout);
    assert!(started.elapsed() < Duration::from_secs(2));

    let cancel = AtomicBool::new(false);
    let started = Instant::now();
    let cancelled = std::thread::scope(|scope| {
        let cancel_ref = &cancel;
        scope.spawn(move || {
            std::thread::sleep(Duration::from_millis(40));
            cancel_ref.store(true, Ordering::Release);
        });
        cache.get_or_resolve(
            out_ssh.as_os_str(),
            "box-out-cancel",
            HostKeys::Verify,
            Instant::now() + WAIT,
            || cancel.load(Ordering::Acquire),
        )
    });
    assert_eq!(cancelled, ResolveOutcome::Cancelled);
    assert!(started.elapsed() < Duration::from_secs(2));

    for pid_file in [&err_pid_file, &out_pid_file] {
        if let Ok(contents) = std::fs::read_to_string(pid_file) {
            for line in contents.lines() {
                let _ = std::process::Command::new("kill")
                    .args(["-9", line.trim()])
                    .status();
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}
