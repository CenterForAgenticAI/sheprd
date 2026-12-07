//! Mocked-HTTP regression tests for Hetzner Cloud, Linode (Akamai), and Vultr
//! server deploy adapters, architecture filtering (ARM64 + x86), Linode gzip
//! user_data compression, and multi-provider OAuth flows.

use super::super::*;
use super::read_http_request;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use std::{
    io::Write,
    net::TcpListener,
    sync::{Arc, Mutex, atomic::AtomicBool},
    thread,
};

fn write_json(stream: &mut std::net::TcpStream, status: &str, body: &str) {
    let resp = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(resp.as_bytes()).unwrap();
}

#[test]
fn hetzner_catalog_supports_both_arm64_and_x86_eur_pricing_and_labels() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let create_body: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let create_body_srv = Arc::clone(&create_body);

    let server = thread::spawn(move || {
        for _ in 0..6 {
            let (mut stream, _) = listener.accept().unwrap();
            let req = read_http_request(&mut stream);
            let first = req.lines().next().unwrap_or("");
            if first.starts_with("GET /server_types") {
                write_json(
                    &mut stream,
                    "200 OK",
                    r#"{"server_types":[
                        {"name":"cax31","description":"CAX31","cores":8,"memory":16.0,"disk":160,"deprecated":false,"architecture":"arm","cpu_type":"shared","prices":[{"location":"nbg1","price_hourly":{"net":"0.0200","gross":"0.0238"},"price_monthly":{"net":"12.49","gross":"14.86"}}]},
                        {"name":"ccx33","description":"CCX33","cores":8,"memory":32.0,"disk":240,"deprecated":false,"architecture":"x86","cpu_type":"dedicated","prices":[{"location":"nbg1","price_hourly":{"net":"0.0770","gross":"0.0916"},"price_monthly":{"net":"48.49","gross":"57.70"}}]},
                        {"name":"cx11","description":"Old","cores":1,"memory":2.0,"disk":20,"deprecated":true,"architecture":"x86","cpu_type":"shared","prices":[]}
                    ]}"#,
                );
            } else if first.starts_with("GET /locations") {
                write_json(
                    &mut stream,
                    "200 OK",
                    r#"{"locations":[{"name":"nbg1","description":"Nuremberg DC Park 1","city":"Nuremberg"}]}"#,
                );
            } else if first.starts_with("GET /ssh_keys") {
                write_json(
                    &mut stream,
                    "200 OK",
                    r#"{"ssh_keys":[{"id":42,"name":"laptop","fingerprint":"aa:bb","public_key":"ssh-ed25519 AAAA"}]}"#,
                );
            } else if first.starts_with("GET /servers?label_selector=") {
                write_json(
                    &mut stream,
                    "200 OK",
                    r#"{"servers":[{"id":501,"name":"sheprd-nbg1-arm","status":"running","created":"2026-12-06T00:00:00Z","datacenter":{"location":{"name":"nbg1"}},"server_type":{"name":"cax31","cores":8,"memory":16.0},"public_net":{"ipv4":{"ip":"198.51.100.7"}}}]}"#,
                );
            } else if first.starts_with("POST /servers") {
                if let Some((_, body)) = req.split_once("\r\n\r\n") {
                    *create_body_srv.lock().unwrap() = Some(body.to_owned());
                }
                write_json(
                    &mut stream,
                    "201 Created",
                    r#"{"server":{"id":502,"name":"sheprd-nbg1-new","status":"running","created":"2026-12-06T00:00:00Z","datacenter":{"location":{"name":"nbg1"}},"server_type":{"name":"cax31","cores":8,"memory":16.0},"public_net":{"ipv4":{"ip":"198.51.100.8"}}}}"#,
                );
            } else if first.starts_with("DELETE /servers/502") {
                write_json(&mut stream, "204 No Content", "");
            } else {
                write_json(
                    &mut stream,
                    "404 Not Found",
                    r#"{"error":{"message":"unexpected"}}"#,
                );
            }
        }
    });

    let provider = HetznerProvider::new(format!("http://{addr}"));
    let catalog = provider.fetch_catalog("hz_tok").unwrap();
    // Deprecated cx11 excluded; both ARM64 cax31 and x86 ccx33 kept with EUR pricing.
    assert_eq!(catalog.sizes.len(), 2);
    assert_eq!(catalog.sizes[0].currency, Currency::Eur);
    assert_eq!(catalog.sizes[0].architecture, CpuArch::Arm64);
    assert_eq!(catalog.sizes[1].architecture, CpuArch::X86_64);
    assert_eq!(
        sizes_for_region_and_arch(&catalog.sizes, "nbg1", ArchFilter::Arm64)
            .iter()
            .map(|s| s.slug.as_str())
            .collect::<Vec<_>>(),
        vec!["cax31"]
    );
    assert_eq!(
        sizes_for_region_and_arch(&catalog.sizes, "nbg1", ArchFilter::X86_64)
            .iter()
            .map(|s| s.slug.as_str())
            .collect::<Vec<_>>(),
        vec!["ccx33"]
    );
    assert_eq!(catalog.servers.len(), 1);
    assert_eq!(catalog.servers[0].provider, ServerProvider::Hetzner);
    assert!(catalog.servers[0].is_ready());

    let created = provider
        .create_server(
            "hz_tok",
            &CreateServerRequest {
                name: "sheprd-nbg1-new".into(),
                region: "nbg1".into(),
                size: "cax31".into(),
                ssh_keys: catalog.ssh_keys.clone(),
                user_data: "#cloud-config\n".into(),
            },
        )
        .unwrap();
    assert_eq!(created.id, "502");
    provider.destroy_server("hz_tok", "502").unwrap();
    server.join().unwrap();

    let sent: serde_json::Value =
        serde_json::from_str(create_body.lock().unwrap().as_deref().unwrap()).unwrap();
    assert_eq!(sent["image"], "ubuntu-24.04");
    assert_eq!(sent["labels"]["sheprd-server"], "true");
    assert_eq!(sent["ssh_keys"][0], 42);
}

#[test]
fn linode_filters_metadata_regions_and_gzips_cloud_init_under_16kb_limit() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let create_body: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let create_body_srv = Arc::clone(&create_body);

    let server = thread::spawn(move || {
        for _ in 0..5 {
            let (mut stream, _) = listener.accept().unwrap();
            let req = read_http_request(&mut stream);
            let first = req.lines().next().unwrap_or("");
            if first.starts_with("GET /linode/types") {
                write_json(
                    &mut stream,
                    "200 OK",
                    r#"{"data":[{"id":"g6-dedicated-8","label":"Dedicated 16GB","class":"dedicated","memory":16384,"vcpus":8,"disk":327680,"price":{"hourly":0.216,"monthly":144.0}}]}"#,
                );
            } else if first.starts_with("GET /regions") {
                write_json(
                    &mut stream,
                    "200 OK",
                    r#"{"data":[
                        {"id":"us-east","label":"Newark, NJ","country":"us","status":"ok","capabilities":["Linodes","Metadata"]},
                        {"id":"legacy-dc","label":"Legacy","country":"us","status":"ok","capabilities":["Linodes"]}
                    ]}"#,
                );
            } else if first.starts_with("GET /profile/sshkeys") {
                write_json(
                    &mut stream,
                    "200 OK",
                    r#"{"data":[{"id":9,"label":"mac","ssh_key":"ssh-ed25519 AAAAC3Nza"}]}"#,
                );
            } else if first.starts_with("GET /linode/instances") {
                write_json(
                    &mut stream,
                    "200 OK",
                    r#"{"data":[{"id":101,"label":"sheprd-us-east-1","status":"running","region":"us-east","type":"g6-dedicated-8","ipv4":["192.0.2.5"],"created":"2026-12-06T00:00:00Z","tags":["sheprd-server"],"specs":{"memory":16384,"vcpus":8}},{"id":102,"label":"other","status":"running","region":"us-east","type":"g6-dedicated-8","ipv4":["192.0.2.6"],"created":"2026-12-06T00:00:00Z","tags":[]}]}"#,
                );
            } else if first.starts_with("POST /linode/instances") {
                if let Some((_, body)) = req.split_once("\r\n\r\n") {
                    *create_body_srv.lock().unwrap() = Some(body.to_owned());
                }
                write_json(
                    &mut stream,
                    "200 OK",
                    r#"{"id":103,"label":"sheprd-us-east-2","status":"provisioning","region":"us-east","type":"g6-dedicated-8","ipv4":["192.0.2.9"],"created":"2026-12-06T00:00:00Z","tags":["sheprd-server"],"specs":{"memory":16384,"vcpus":8}}"#,
                );
            } else {
                write_json(
                    &mut stream,
                    "404 Not Found",
                    r#"{"errors":[{"reason":"unexpected"}]}"#,
                );
            }
        }
    });

    let provider = LinodeProvider::new(format!("http://{addr}"));
    let catalog = provider.fetch_catalog("linode_tok").unwrap();
    // Legacy region without Metadata capability is excluded.
    assert_eq!(catalog.regions.len(), 1);
    assert_eq!(catalog.regions[0].slug, "us-east");
    // Only tagged sheprd-server instance is listed.
    assert_eq!(catalog.servers.len(), 1);
    assert_eq!(catalog.servers[0].id, "101");
    assert_eq!(catalog.sizes[0].disk_gb, 320);

    // Render full real cloud-init and verify gzipped base64 stays well under Linode's 16,384 byte limit!
    let real_yaml = render_cloud_init(&CloudInitParams {
        server_name: "sheprd-us-east-2".into(),
        custom_domain: None,
        listen_token: "listen123".into(),
        bootstrap_secret: "boot123".into(),
        enrollment: None,
        agents: vec![CodingAgent::Claude, CodingAgent::Codex],
    })
    .unwrap();
    // setup.sh is base64-encoded in write_files; verify it includes Hetzner metadata IP lookup.
    let setup_b64 = real_yaml
        .split("/opt/sheprd-server/setup.sh")
        .nth(1)
        .and_then(|rest| {
            rest.lines()
                .find(|l| l.trim_start().starts_with("content:"))
        })
        .map(|l| l.trim().trim_start_matches("content:").trim())
        .unwrap();
    let setup_sh = String::from_utf8(STANDARD.decode(setup_b64).unwrap()).unwrap();
    assert!(setup_sh.contains("hetzner/v1/metadata/public-ipv4"));

    let created = provider
        .create_server(
            "linode_tok",
            &CreateServerRequest {
                name: "sheprd-us-east-2".into(),
                region: "us-east".into(),
                size: "g6-dedicated-8".into(),
                ssh_keys: catalog.ssh_keys.clone(),
                user_data: real_yaml,
            },
        )
        .unwrap();
    assert_eq!(created.id, "103");
    server.join().unwrap();

    let sent: serde_json::Value =
        serde_json::from_str(create_body.lock().unwrap().as_deref().unwrap()).unwrap();
    let user_data_b64 = sent["metadata"]["user_data"].as_str().unwrap();
    assert!(
        user_data_b64.len() < 16_384,
        "Linode gzipped base64 user_data must fit under 16 KiB, got {} bytes",
        user_data_b64.len()
    );
    let decoded = STANDARD.decode(user_data_b64).unwrap();
    assert_eq!(&decoded[..2], &[0x1f, 0x8b], "must be gzip magic header");
    assert_eq!(sent["authorized_keys"][0], "ssh-ed25519 AAAAC3Nza");
    assert!(sent["root_pass"].as_str().unwrap().len() >= 24);
}

#[test]
fn vultr_handles_uuids_masks_zero_ip_and_resolves_ubuntu_os_id() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let create_body: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let create_body_srv = Arc::clone(&create_body);

    let server = thread::spawn(move || {
        for _ in 0..7 {
            let (mut stream, _) = listener.accept().unwrap();
            let req = read_http_request(&mut stream);
            let first = req.lines().next().unwrap_or("");
            if first.starts_with("GET /plans") {
                write_json(
                    &mut stream,
                    "200 OK",
                    r#"{"plans":[{"id":"voc-c-8c-16gb-150s-amd","vcpu_count":8,"ram":16384,"disk":150,"monthly_cost":160.0,"hourly_cost":0.238,"type":"voc-c","locations":["ewr","lhr"]}]}"#,
                );
            } else if first.starts_with("GET /regions") {
                write_json(
                    &mut stream,
                    "200 OK",
                    r#"{"regions":[{"id":"ewr","city":"New Jersey","country":"US"}]}"#,
                );
            } else if first.starts_with("GET /ssh-keys") {
                write_json(
                    &mut stream,
                    "200 OK",
                    r#"{"ssh_keys":[{"id":"cb676a46-66fd-4dfb-b839-443f2e6c0b60","name":"phone"}]}"#,
                );
            } else if first.starts_with("GET /instances?tag=") {
                write_json(&mut stream, "200 OK", r#"{"instances":[]}"#);
            } else if first.starts_with("GET /os") {
                write_json(
                    &mut stream,
                    "200 OK",
                    r#"{"os":[{"id":2284,"name":"Ubuntu 24.04 LTS x64","arch":"x64","family":"ubuntu"}]}"#,
                );
            } else if first.starts_with("POST /instances") {
                if let Some((_, body)) = req.split_once("\r\n\r\n") {
                    *create_body_srv.lock().unwrap() = Some(body.to_owned());
                }
                write_json(
                    &mut stream,
                    "202 Accepted",
                    r#"{"instance":{"id":"inst-uuid-99","label":"sheprd-ewr-1","status":"pending","region":"ewr","plan":"voc-c-8c-16gb-150s-amd","vcpu_count":8,"ram":16384,"main_ip":"0.0.0.0","date_created":"2026-12-06T00:00:00Z"}}"#,
                );
            } else if first.starts_with("GET /instances/inst-uuid-99") {
                write_json(
                    &mut stream,
                    "200 OK",
                    r#"{"instance":{"id":"inst-uuid-99","label":"sheprd-ewr-1","status":"active","region":"ewr","plan":"voc-c-8c-16gb-150s-amd","vcpu_count":8,"ram":16384,"main_ip":"203.0.113.55","date_created":"2026-12-06T00:00:00Z"}}"#,
                );
            } else {
                write_json(&mut stream, "404 Not Found", r#"{"error":"unexpected"}"#);
            }
        }
    });

    let provider = VultrProvider::new(format!("http://{addr}"));
    let catalog = provider.fetch_catalog("vultr_tok").unwrap();
    assert_eq!(catalog.sizes[0].slug, "voc-c-8c-16gb-150s-amd");
    assert_eq!(
        catalog.ssh_keys[0].id,
        "cb676a46-66fd-4dfb-b839-443f2e6c0b60"
    );

    let created = provider
        .create_server(
            "vultr_tok",
            &CreateServerRequest {
                name: "sheprd-ewr-1".into(),
                region: "ewr".into(),
                size: "voc-c-8c-16gb-150s-amd".into(),
                ssh_keys: catalog.ssh_keys.clone(),
                user_data: "#cloud-config\n".into(),
            },
        )
        .unwrap();
    // Placeholder 0.0.0.0 must be masked as None so wait_for_public_ip keeps polling!
    assert_eq!(created.id, "inst-uuid-99");
    assert_eq!(created.ipv4, None);
    assert!(!created.is_ready());

    let cancel = AtomicBool::new(false);
    let ready = wait_for_public_ip(&provider, "vultr_tok", "inst-uuid-99", &cancel).unwrap();
    assert_eq!(ready.ipv4.as_deref(), Some("203.0.113.55"));
    assert!(ready.is_ready());
    server.join().unwrap();

    let sent: serde_json::Value =
        serde_json::from_str(create_body.lock().unwrap().as_deref().unwrap()).unwrap();
    assert_eq!(sent["os_id"], 2284);
    assert_eq!(sent["sshkey_id"][0], "cb676a46-66fd-4dfb-b839-443f2e6c0b60");
    assert_eq!(
        STANDARD
            .decode(sent["user_data"].as_str().unwrap())
            .unwrap(),
        b"#cloud-config\n"
    );
}

#[test]
fn linode_and_vultr_oauth_url_and_token_helpers_work() {
    let linode_url = build_linode_authorize_url(
        LINODE_OAUTH_BASE,
        "linode-cid",
        LINODE_MOBILE_REDIRECT_URI,
        "st123",
    )
    .unwrap();
    assert!(linode_url.contains("response_type=token"));
    assert!(linode_url.contains("client_id=linode-cid"));
    assert!(linode_url.contains("linodes%3Aread_write"));

    let tokens = parse_linode_fragment(
        "#access_token=lin_tok_abc&expires_in=7200&state=st123",
        "linode-cid",
        "st123",
    )
    .unwrap();
    assert_eq!(tokens.access_token, "lin_tok_abc");
    assert!(tokens.expires_at_unix.is_some());
    assert!(parse_linode_fragment("#access_token=x&state=wrong", "linode-cid", "st123").is_err());

    let vultr_url = build_vultr_authorize_url(
        VULTR_OAUTH_BASE,
        "vultr-cid",
        VULTR_MOBILE_REDIRECT_URI,
        "vst99",
        "challenge123",
    )
    .unwrap();
    assert!(vultr_url.contains("response_type=code"));
    assert!(vultr_url.contains("code_challenge=challenge123"));
    assert!(vultr_url.contains("code_challenge_method=S256"));
}
