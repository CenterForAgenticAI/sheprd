use super::*;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::atomic::AtomicBool,
    thread,
};

/// Reads an entire HTTP/1.1 request (headers up to `\r\n\r\n` plus the full
/// `Content-Length` body) so mock servers never observe split header/body TCP packets.
fn read_http_request(stream: &mut TcpStream) -> String {
    let mut data = Vec::with_capacity(1024);
    let mut chunk = [0u8; 4096];
    let header_end = loop {
        let n = stream.read(&mut chunk).unwrap();
        if n == 0 {
            return String::from_utf8_lossy(&data).into_owned();
        }
        data.extend_from_slice(&chunk[..n]);
        if let Some(pos) = data.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos + 4;
        }
    };
    let headers = String::from_utf8_lossy(&data[..header_end]);
    let content_len: usize = headers
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.eq_ignore_ascii_case("content-length")
                .then(|| value.trim().parse::<usize>().ok())
                .flatten()
        })
        .unwrap_or(0);
    while data.len() < header_end + content_len {
        let n = stream.read(&mut chunk).unwrap();
        if n == 0 {
            break;
        }
        data.extend_from_slice(&chunk[..n]);
    }
    String::from_utf8_lossy(&data).into_owned()
}

fn sample_sizes() -> Vec<DropletSize> {
    vec![
        DropletSize {
            slug: "s-1vcpu-1gb".into(),
            memory_mb: 1024,
            vcpus: 1,
            disk_gb: 25,
            price_monthly: 6.0,
            price_hourly: 0.009,
            regions: vec!["nyc3".into(), "fra1".into()],
            available: true,
            description: "Basic".into(),
        },
        DropletSize {
            slug: "c-8".into(),
            memory_mb: 16384,
            vcpus: 8,
            disk_gb: 100,
            price_monthly: 168.0,
            price_hourly: 0.25,
            regions: vec!["nyc3".into()],
            available: true,
            description: "CPU-Optimized".into(),
        },
        DropletSize {
            slug: "c-60".into(),
            memory_mb: 122880,
            vcpus: 60,
            disk_gb: 750,
            price_monthly: 1260.0,
            price_hourly: 1.875,
            regions: vec!["nyc3".into(), "fra1".into()],
            available: true,
            description: "CPU-Optimized".into(),
        },
        DropletSize {
            slug: "m3-32vcpu-256gb".into(),
            memory_mb: 262144,
            vcpus: 32,
            disk_gb: 960,
            price_monthly: 2100.0,
            price_hourly: 3.125,
            regions: vec!["nyc3".into(), "fra1".into()],
            available: true,
            description: "Memory-Optimized".into(),
        },
    ]
}

#[test]
fn sizes_filter_filters_tiny_and_keeps_biggest_droplets() {
    let nyc = sizes_for_region(&sample_sizes(), "nyc3");
    let slugs: Vec<&str> = nyc.iter().map(|s| s.slug.as_str()).collect();
    // 1 GB droplet excluded; 60-vCPU and 256 GB monster droplets included and ordered.
    assert_eq!(slugs, vec!["c-8", "m3-32vcpu-256gb", "c-60"]);
}

#[test]
fn resolve_size_falls_back_when_region_lacks_exact_slug() {
    let sizes = sample_sizes();
    assert_eq!(
        resolve_size_for_region("c-8", "nyc3", &sizes).as_deref(),
        Some("c-8")
    );
    // fra1 lacks c-8, so it falls back to the closest available beefy size in fra1.
    assert_eq!(
        resolve_size_for_region("c-8", "fra1", &sizes).as_deref(),
        Some("c-60")
    );
    assert_eq!(resolve_size_for_region("c-8", "nowhere", &sizes), None);
}

#[test]
fn server_name_and_domain_validation_reject_injection() {
    assert_eq!(normalize_server_name("My-Box-1").unwrap(), "my-box-1");
    assert!(normalize_server_name("-bad").is_err());
    assert!(normalize_server_name("bad;rm -rf /").is_err());

    assert_eq!(
        normalize_domain("  box.example.org. ").unwrap().as_deref(),
        Some("box.example.org")
    );
    assert_eq!(normalize_domain("   ").unwrap(), None);
    assert!(normalize_domain("not a domain").is_err());
    assert!(normalize_domain("singlelabel").is_err());
}

#[test]
fn cloud_init_embeds_pinned_core_relay_and_enrollment() {
    let rendered = render_cloud_init(&CloudInitParams {
        server_name: "sheprd-nyc3-ab12".into(),
        custom_domain: None,
        bootstrap_secret: "boot_sec_456".into(),
        enrollment: Some(ClientEnrollment::Phone {
            device_id: "dev-1".into(),
            name: "iPhone".into(),
            public_key: "BPublicKeyData".into(),
            dial: "DialPub".into(),
            tunnel: "TunnelPub".into(),
        }),
        agents: vec![
            CodingAgent::Claude,
            CodingAgent::Codex,
            CodingAgent::OpenCode,
            CodingAgent::Kimi,
        ],
    })
    .unwrap();

    assert!(rendered.starts_with("#cloud-config\n"));
    assert!(rendered.contains("ssh_pwauth: false"));
    assert!(rendered.contains("ssh_pwauth: false\n"));
    assert!(rendered.contains("/opt/sheprd-relay/compose.yml"));
    assert!(rendered.contains("/opt/sheprd-relay/Caddyfile"));
    assert!(rendered.contains("/opt/sheprd-server/setup.sh"));

    // Decode the embedded setup script and verify parallel install & bootstrap details.
    let setup_b64 = rendered
        .split("path: /opt/sheprd-server/setup.sh\n")
        .nth(1)
        .unwrap()
        .lines()
        .find_map(|line| line.trim().strip_prefix("content: "))
        .unwrap();
    let setup = String::from_utf8(STANDARD.decode(setup_b64).unwrap()).unwrap();
    assert!(setup.contains("install_sheprd &"));
    assert!(setup.contains("install_relay &"));
    assert!(setup.contains("cosign"));
    assert!(setup.contains("herdr-core.service"));
    assert!(setup.contains("sheprd-remote-control.service"));
    assert!(setup.contains("sheprd-bootstrap-shred"));
    assert!(setup.contains("LISTEN_TOKEN=$(openssl rand -hex 24)"));
    assert!(setup.contains("sheprd-block-imds.service"));
    assert!(setup.contains("\"listen_token\": listen_token"));
    assert!(setup.contains("boot_sec_456"));
    assert!(setup.contains("write_status"));
    assert!(setup.contains("up -d caddy"));
    assert!(setup.contains("api.ipify.org"));
    assert!(setup.contains("ensure_cosign"));
    assert!(setup.contains("\"$COSIGN\" verify-blob"));
    assert!(setup.contains("${RC_BIN}.sig"));
    assert!(setup.contains("${ACP_TGZ}.sig"));
    assert!(!setup.contains("NOPASSWD"));
    assert!(setup.contains("sudo -u sheprd -H /opt/sheprd-server/install-agents.sh"));
    assert!(setup.contains("chmod 700 /opt/sheprd-relay/bootstrap"));
    assert!(setup.contains("chmod 700 bootstrap"));
    assert!(setup.contains("chmod -R go-rwx /var/lib/cloud/instance"));
    assert!(setup.contains("rm -f /var/lib/cloud/instance/user-data*"));
    assert!(setup.contains("0o600"));
    assert!(!setup.contains("0o644"));

    let agents_b64 = rendered
        .split("path: /opt/sheprd-server/install-agents.sh\n")
        .nth(1)
        .unwrap()
        .lines()
        .find_map(|line| line.trim().strip_prefix("content: "))
        .unwrap();
    let agents_script = String::from_utf8(STANDARD.decode(agents_b64).unwrap()).unwrap();
    assert!(!agents_script.contains("nodesource"));
    assert!(!agents_script.contains("| bash"));
    assert!(!agents_script.contains("claude.ai/install.sh"));
    assert!(!agents_script.contains("opencode.ai/install"));
    assert!(!agents_script.contains("astral.sh/uv/install.sh"));
    assert!(agents_script.contains("fetch_verified"));
    assert!(agents_script.contains("sha256sum -c -"));
    assert!(agents_script.contains("downloads.claude.ai/claude-code-releases/"));
    assert!(agents_script.contains("anomalyco/opencode/releases/download/"));
    assert!(agents_script.contains("astral-sh/uv/releases/download/"));
    assert!(agents_script.contains("@agentclientprotocol/claude-agent-acp@"));
    assert!(agents_script.contains("@openai/codex@"));
    assert!(agents_script.contains("@agentclientprotocol/codex-acp@"));
    assert!(agents_script.contains("kimi-cli==1.52.0"));
    assert!(agents_script.contains("npm install --ignore-scripts -g --prefix \"$HOME/.local\""));

    let caddy_b64 = rendered
        .split("path: /opt/sheprd-relay/Caddyfile\n")
        .nth(1)
        .unwrap()
        .lines()
        .find_map(|line| line.trim().strip_prefix("content: "))
        .unwrap();
    let caddy = String::from_utf8(STANDARD.decode(caddy_b64).unwrap()).unwrap();
    assert!(caddy.contains("route /bootstrap* {"));
    assert!(caddy.contains("/bootstrap/info"));
    assert!(caddy.contains("/bootstrap/status"));
    assert!(caddy.contains("/status.json"));
    assert!(!caddy.contains("handle /bootstrap*"));
}

#[test]
fn client_fetches_catalog_and_destroys_against_mock_server() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();

    let server = thread::spawn(move || {
        for _ in 0..5 {
            let (mut stream, _) = listener.accept().unwrap();
            let req = read_http_request(&mut stream);
            let first = req.lines().next().unwrap_or("");
            let (status, body) = if first.starts_with("GET /sizes") {
                (
                    "200 OK",
                    r#"{"sizes":[{"slug":"c-60","memory":122880,"vcpus":60,"disk":750,"price_monthly":1260.0,"price_hourly":1.875,"regions":["nyc3"],"available":true,"description":"CPU-Optimized"}]}"#,
                )
            } else if first.starts_with("GET /regions") {
                (
                    "200 OK",
                    r#"{"regions":[{"slug":"nyc3","name":"New York 3","available":true}]}"#,
                )
            } else if first.starts_with("GET /account/keys") {
                (
                    "200 OK",
                    r#"{"ssh_keys":[{"id":42,"name":"laptop","fingerprint":"aa:bb"}]}"#,
                )
            } else if first.starts_with("GET /droplets") {
                (
                    "200 OK",
                    r#"{"droplets":[{"id":99,"name":"sheprd-nyc3-1234","status":"active","memory":122880,"vcpus":60,"size_slug":"c-60","created_at":"2026-12-06T00:00:00Z","region":{"slug":"nyc3"},"networks":{"v4":[{"ip_address":"203.0.113.10","type":"public"}]}}]}"#,
                )
            } else if first.starts_with("DELETE /droplets/99") {
                ("204 No Content", "")
            } else {
                ("404 Not Found", r#"{"message":"not found"}"#)
            };
            let resp = format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(resp.as_bytes()).unwrap();
        }
    });

    let client = Client::new(format!("http://{addr}"));
    let catalog = client.fetch_catalog("dop_v1_test").unwrap();
    assert_eq!(catalog.sizes.len(), 1);
    assert_eq!(catalog.sizes[0].slug, "c-60");
    assert_eq!(catalog.regions.len(), 1);
    assert_eq!(catalog.ssh_keys.len(), 1);
    assert_eq!(catalog.droplets.len(), 1);
    assert_eq!(
        catalog.droplets[0].relay_url().as_deref(),
        Some("https://203-0-113-10.sslip.io")
    );
    client.destroy_droplet("dop_v1_test", 99).unwrap();
    server.join().unwrap();
}

#[test]
fn poll_bootstrap_streams_live_status_and_reads_authenticated_info() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();

    let server = thread::spawn(move || {
        // Poll 1: /bootstrap/info -> 404, /bootstrap/status -> 200 (in progress), /healthz -> 200 ok
        // Poll 2: /bootstrap/info -> 200 (complete)
        let mut info_hits = 0usize;
        for _ in 0..4 {
            let (mut stream, _) = listener.accept().unwrap();
            let req = read_http_request(&mut stream);
            let first = req.lines().next().unwrap_or("");
            let authed = req
                .to_ascii_lowercase()
                .contains("authorization: bearer secret123");
            let (status, body) = if first.starts_with("GET /healthz") {
                ("200 OK", "ok")
            } else if first.starts_with("GET /bootstrap/status") && authed {
                (
                    "200 OK",
                    r#"{"phase":"installing","message":"Verifying private relay...","progress":58,"steps":[{"id":"firewall","label":"Configure firewall & network","state":"done"},{"id":"relay","label":"Verify & start private relay","state":"running"}]}"#,
                )
            } else if first.starts_with("GET /bootstrap/info") && authed {
                info_hits += 1;
                if info_hits == 1 {
                    ("404 Not Found", "")
                } else {
                    (
                        "200 OK",
                        r#"{"computer":"sheprd-nyc3-ab12","relay":"https://203-0-113-10.sslip.io","fingerprint":"AA:BB","route":"route1","identity":"ident1","relays":["https://203-0-113-10.sslip.io"],"listen_token":"ltok_from_droplet"}"#,
                    )
                }
            } else {
                ("404 Not Found", "")
            };
            let resp = format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(resp.as_bytes()).unwrap();
        }
    });

    let client = Client::new(format!("http://{addr}"));
    let cancel = AtomicBool::new(false);
    let relay_seen = AtomicBool::new(false);
    let statuses = std::sync::Mutex::new(Vec::<BootstrapStatus>::new());
    let info = client
        .poll_bootstrap(
            &format!("http://{addr}"),
            "secret123",
            Some("127.0.0.1"),
            &cancel,
            || {
                relay_seen.store(true, Ordering::Release);
            },
            |status| {
                statuses.lock().unwrap().push(status);
            },
        )
        .unwrap();
    assert!(relay_seen.load(Ordering::Acquire));
    assert_eq!(info.computer, "sheprd-nyc3-ab12");
    assert_eq!(info.route, "route1");
    assert_eq!(info.listen_token, "ltok_from_droplet");
    let seen = statuses.lock().unwrap();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].phase, "installing");
    assert_eq!(seen[0].progress, 58);
    assert_eq!(seen[0].steps.len(), 2);
    assert_eq!(seen[0].steps[0].state, BootstrapStepState::Done);
    assert_eq!(seen[0].steps[1].state, BootstrapStepState::Running);
    server.join().unwrap();
}

#[test]
fn poll_bootstrap_fails_fast_when_status_reports_failure() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();

    let server = thread::spawn(move || {
        for _ in 0..2 {
            let (mut stream, _) = listener.accept().unwrap();
            let req = read_http_request(&mut stream);
            let first = req.lines().next().unwrap_or("");
            let (status, body) = if first.starts_with("GET /bootstrap/status") {
                (
                    "200 OK",
                    r#"{"phase":"failed","message":"Setup failed","progress":40,"steps":[],"error":"cosign verification failed"}"#,
                )
            } else {
                ("404 Not Found", "")
            };
            let resp = format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(resp.as_bytes()).unwrap();
        }
    });

    let client = Client::new(format!("http://{addr}"));
    let cancel = AtomicBool::new(false);
    let err = client
        .poll_bootstrap(
            &format!("http://{addr}"),
            "secret123",
            None,
            &cancel,
            || {},
            |_| {},
        )
        .unwrap_err();
    assert!(
        matches!(err, Error::BootstrapFailed(msg) if msg.contains("cosign verification failed"))
    );
    server.join().unwrap();
}

#[test]
fn verify_resolved_ips_rejects_spoofed_sslip_dns() {
    use std::net::IpAddr;
    let droplet_ip: IpAddr = "203.0.113.10".parse().unwrap();
    let attacker_ip: IpAddr = "198.51.100.99".parse().unwrap();
    assert!(api::verify_resolved_ips("203-0-113-10.sslip.io", droplet_ip, &[droplet_ip]).is_ok());
    let err = api::verify_resolved_ips(
        "203-0-113-10.sslip.io",
        droplet_ip,
        &[droplet_ip, attacker_ip],
    )
    .unwrap_err();
    assert!(matches!(err, Error::BootstrapFailed(msg) if msg.contains("198.51.100.99")));
}

#[test]
fn oauth_dcr_pkce_loopback_and_refresh_flow() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();

    let server = thread::spawn(move || {
        for _ in 0..3 {
            let (mut stream, _) = listener.accept().unwrap();
            let req = read_http_request(&mut stream);
            let first = req.lines().next().unwrap_or("");
            let (status, body) = if first.starts_with("POST /v1/oauth/register") {
                ("201 Created", r#"{"client_id":"cid-public-123"}"#)
            } else if first.starts_with("POST /v1/oauth/token")
                && req.contains("grant_type=authorization_code")
            {
                (
                    "200 OK",
                    r#"{"access_token":"doo_v1_initial","refresh_token":"dor_v1_r1","expires_in":3600}"#,
                )
            } else if first.starts_with("POST /v1/oauth/token")
                && req.contains("grant_type=refresh_token")
                && req.contains("refresh_token=dor_v1_r1")
            {
                (
                    "200 OK",
                    r#"{"access_token":"doo_v1_refreshed","refresh_token":"dor_v1_r2","expires_in":3600}"#,
                )
            } else {
                ("400 Bad Request", r#"{"error":"unexpected"}"#)
            };
            let resp = format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(resp.as_bytes()).unwrap();
        }
    });

    let oauth = OAuthClient::new(format!("http://{addr}"));
    let pending = oauth.begin_loopback().unwrap();
    let parsed_auth = url::Url::parse(&pending.url).unwrap();
    let params: std::collections::HashMap<_, _> = parsed_auth.query_pairs().into_owned().collect();
    assert_eq!(
        params.get("client_id").map(String::as_str),
        Some("cid-public-123")
    );
    assert_eq!(
        params.get("code_challenge_method").map(String::as_str),
        Some("S256")
    );
    let state = params["state"].clone();
    let callback_uri = pending.redirect_uri.clone();

    let browser = thread::spawn(move || {
        let url = format!("{callback_uri}?code=authcode99&state={state}");
        let resp = ureq::get(&url).call().unwrap();
        assert_eq!(resp.status().as_u16(), 200);
    });

    let tokens = pending.finish(|| false).unwrap();
    browser.join().unwrap();
    assert_eq!(tokens.access_token, "doo_v1_initial");
    assert_eq!(tokens.refresh_token.as_deref(), Some("dor_v1_r1"));

    let refreshed = oauth.refresh("cid-public-123", "dor_v1_r1").unwrap();
    assert_eq!(refreshed.access_token, "doo_v1_refreshed");
    assert_eq!(refreshed.refresh_token.as_deref(), Some("dor_v1_r2"));
    server.join().unwrap();
}

#[test]
fn cancelling_deploy_destroys_created_droplet() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let deleted = std::sync::Arc::new(AtomicBool::new(false));
    let deleted_srv = std::sync::Arc::clone(&deleted);

    let server = thread::spawn(move || {
        for _ in 0..2 {
            let (mut stream, _) = listener.accept().unwrap();
            let req = read_http_request(&mut stream);
            let first = req.lines().next().unwrap_or("");
            let (status, body) = if first.starts_with("POST /droplets") {
                (
                    "202 Accepted",
                    r#"{"droplet":{"id":777,"name":"sheprd-nyc3-canc","status":"new","memory":16384,"vcpus":8,"size_slug":"c-8","created_at":"2026-12-06T00:00:00Z","region":{"slug":"nyc3"},"networks":{"v4":[]}}}"#,
                )
            } else if first.starts_with("DELETE /droplets/777") {
                deleted_srv.store(true, Ordering::Release);
                ("204 No Content", "")
            } else {
                ("404 Not Found", r#"{"message":"unexpected"}"#)
            };
            let resp = format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(resp.as_bytes()).unwrap();
        }
    });

    let client = Client::new(format!("http://{addr}"));
    let cancel = AtomicBool::new(false);
    let request = DeployRequest {
        token: "dop_v1_test".into(),
        server_name: "sheprd-nyc3-canc".into(),
        region: "nyc3".into(),
        size_slug: "c-8".into(),
        custom_domain: None,
        ssh_key_ids: vec![],
        enrollment: None,
        agents: vec![],
        live_sizes: sample_sizes(),
    };
    let err = deploy_server(&client, &request, &cancel, |step| {
        if let DeployStep::WaitingForIp { droplet } = step {
            assert_eq!(droplet.id, 777);
            cancel.store(true, Ordering::Release);
        }
    })
    .unwrap_err();
    assert!(matches!(err, Error::Cancelled));
    server.join().unwrap();
    assert!(deleted.load(Ordering::Acquire));
}
