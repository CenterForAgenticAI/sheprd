use super::*;
use std::net::TcpListener;

#[test]
fn classifies_lan_tailscale_relay_and_ssh_targets() {
    assert_eq!(classify_ssh_target("m4-pro-1.local"), RouteKind::Lan);
    assert_eq!(classify_ssh_target("penso@192.168.1.42"), RouteKind::Lan);
    assert_eq!(classify_ssh_target("10.0.0.5:2222"), RouteKind::Lan);
    assert_eq!(classify_ssh_target("172.16.4.9"), RouteKind::Lan);
    assert_eq!(classify_ssh_target("[fe80::1]:22"), RouteKind::Lan);

    assert_eq!(
        classify_ssh_target("m4-pro-1.taile9ca9.ts.net"),
        RouteKind::Tailscale
    );
    assert_eq!(
        classify_ssh_target("penso@100.99.80.46"),
        RouteKind::Tailscale
    );
    assert_eq!(
        classify_ssh_target("ssh://me@[fd7a:115c:a1e0::1]:22"),
        RouteKind::Tailscale
    );

    assert_eq!(
        classify_ssh_target("penso@r-73d6e8be8c302847.sheprd.invalid"),
        RouteKind::Relay
    );

    assert_eq!(classify_ssh_target("build.example.com"), RouteKind::Ssh);
    assert_eq!(classify_ssh_target("m4-pro-1"), RouteKind::Ssh);
    assert_eq!(classify_ssh_target("100.63.255.255"), RouteKind::Ssh);
    assert_eq!(classify_ssh_target("100.128.0.1"), RouteKind::Ssh);
}

#[test]
fn extracts_short_relay_region_labels() {
    assert_eq!(
        relay_url_label("https://fra1.relay.sheprd.org"),
        Some("fra1".into())
    );
    assert_eq!(
        relay_url_label("https://iad1.relay.sheprd.org/v1"),
        Some("iad1".into())
    );
    assert_eq!(
        relay_url_label("https://relay.example.com:443"),
        Some("relay.example.com".into())
    );
    assert_eq!(relay_url_label(""), None);
}

#[test]
fn reads_relay_region_from_last_path_or_host_record() {
    let dir = tempfile::tempdir().unwrap();
    let id = "73d6e8be8c302847";
    let hosts_dir = dir.path().join("desktop").join("hosts");
    fs::create_dir_all(&hosts_dir).unwrap();
    fs::write(
        hosts_dir.join(format!("{id}.json")),
        r#"{"relays":["https://iad1.relay.sheprd.org"]}"#,
    )
    .unwrap();
    assert_eq!(relay_region_in(dir.path(), id), Some("iad1".into()));

    let paths_dir = dir.path().join("desktop").join("paths");
    fs::create_dir_all(&paths_dir).unwrap();
    fs::write(paths_dir.join(id), "https://fra1.relay.sheprd.org\n").unwrap();
    assert_eq!(relay_region_in(dir.path(), id), Some("fra1".into()));
}

#[test]
fn direct_tcp_probe_succeeds_for_ssh_banner_and_rejects_non_ssh() {
    let Ok(listener) = TcpListener::bind("127.0.0.1:0") else {
        return;
    };
    let port = listener.local_addr().unwrap().port();
    // Skip gracefully in sandboxes that disallow loopback TCP connect.
    if TcpStream::connect_timeout(
        &SocketAddr::from(([127, 0, 0, 1], port)),
        Duration::from_millis(200),
    )
    .is_err()
    {
        return;
    }
    let _ = listener.accept();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let _ = stream.write_all(b"SSH-2.0-OpenSSH_9.9\r\n");
    });
    let rtt = probe_direct_tcp("127.0.0.1", port, Duration::from_secs(2));
    server.join().unwrap();
    assert!(rtt.is_some());

    let bad_listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let bad_port = bad_listener.local_addr().unwrap().port();
    let bad_server = std::thread::spawn(move || {
        let (mut stream, _) = bad_listener.accept().unwrap();
        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\n");
    });
    let rtt = probe_direct_tcp("127.0.0.1", bad_port, Duration::from_secs(2));
    bad_server.join().unwrap();
    assert!(rtt.is_none());
}

#[test]
fn parse_direct_probe_skips_proxied_targets() {
    let plain = b"hostname 192.168.1.50\nport 22\nproxycommand none\nproxyjump none\n";
    assert_eq!(
        parse_direct_probe(plain),
        Some(DirectProbeTarget {
            host: "192.168.1.50".into(),
            port: 22,
        })
    );
    let proxied = b"hostname box\nport 22\nproxycommand nc %h %p\n";
    assert_eq!(parse_direct_probe(proxied), None);
    let jumped = b"hostname box\nport 22\nproxyjump bastion\n";
    assert_eq!(parse_direct_probe(jumped), None);
}
