use super::*;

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
{extra}"
    )
    .into_bytes()
}

#[test]
fn canonical_identity_merges_case_and_none_defaults() {
    let a = parse(
        &sample("proxycommand none\nproxyjump none\nhostkeyalias none\n"),
        HostKeys::Verify,
    )
    .unwrap();
    let b = parse(
        b"user penso\nhostname m4-pro-4.taile9ca9.ts.net\nport 22\nidentityfile ~/.ssh/id_ed25519_sk\nidentitiesonly NO\nsecuritykeyprovider internal\nforwardagent no\nuserknownhostsfile /Users/penso/.ssh/known_hosts\nglobalknownhostsfile /etc/ssh/ssh_known_hosts\n",
        HostKeys::Verify,
    )
    .unwrap();
    assert_eq!(a, b);
    assert_eq!(a.host, "m4-pro-4.taile9ca9.ts.net");
}

#[test]
fn distinct_accounts_keys_proxies_and_host_key_policies_never_collide() {
    let base = parse(&sample(""), HostKeys::Verify).unwrap();

    // Different account on the same host.
    let other_user = parse(
        &String::from_utf8(sample(""))
            .unwrap()
            .replace("user penso", "user deploy")
            .into_bytes(),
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
        HostKeys::Verify,
    )
    .unwrap();
    assert_ne!(base, other_key);

    // Different IdentitiesOnly / IdentityAgent / CertificateFile / Proxy / Port.
    let identities_only = parse(
        &String::from_utf8(sample(""))
            .unwrap()
            .replace("identitiesonly no", "identitiesonly yes")
            .into_bytes(),
        HostKeys::Verify,
    )
    .unwrap();
    assert_ne!(base, identities_only);

    let no_agent = parse(&sample("identityagent none\n"), HostKeys::Verify).unwrap();
    assert_ne!(base, no_agent);

    let with_cert = parse(
        &sample("certificatefile ~/.ssh/id-cert.pub\n"),
        HostKeys::Verify,
    )
    .unwrap();
    assert_ne!(base, with_cert);

    let via_jump = parse(&sample("proxyjump bastion\n"), HostKeys::Verify).unwrap();
    assert_ne!(base, via_jump);

    let via_proxy = parse(&sample("proxycommand nc %h %p\n"), HostKeys::Verify).unwrap();
    assert_ne!(base, via_proxy);

    let other_port = parse(
        &String::from_utf8(sample(""))
            .unwrap()
            .replace("port 22", "port 2222")
            .into_bytes(),
        HostKeys::Verify,
    )
    .unwrap();
    assert_ne!(base, other_port);

    // Unverified host-key policy must stay strictly isolated from verified.
    let skip_keys = parse(&sample(""), HostKeys::Skip).unwrap();
    assert_ne!(base, skip_keys);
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
        parse(&output.stdout, HostKeys::Verify).unwrap()
    };

    let same_a = resolve_alias("same-a");
    let same_b = resolve_alias("same-b");
    let diff_user = resolve_alias("diff-user");
    let diff_key = resolve_alias("diff-key");

    assert_eq!(same_a, same_b, "identical aliases must share one identity");
    assert_ne!(same_a, diff_user, "different users must stay isolated");
    assert_ne!(same_a, diff_key, "different keys must stay isolated");
    assert_ne!(diff_user, diff_key);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn user_control_path_detection_tracks_configured_paths() {
    let absent = parse(&sample(""), HostKeys::Verify).unwrap();
    assert!(!absent.has_user_control_path);

    let none = parse(&sample("controlpath none\n"), HostKeys::Verify).unwrap();
    assert!(!none.has_user_control_path);

    let configured = parse(&sample("controlpath ~/.ssh/cm-%C\n"), HostKeys::Verify).unwrap();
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
    let keys: Vec<Key> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..6)
            .map(|_| {
                scope.spawn(|| cache.get_or_resolve(program.as_os_str(), "box", HostKeys::Verify))
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    assert!(keys.iter().all(|k| k == &keys[0]));
    assert!(matches!(keys[0], Key::Resolved(_)));
    let runs = std::fs::read_to_string(&log).unwrap().lines().count();
    assert_eq!(runs, 1, "expected single-flight ssh -G coalescing");
    let _ = std::fs::remove_dir_all(&dir);
}
