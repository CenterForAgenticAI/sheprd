//! An app other than Sheprd with servers of its own.
use super::{
    http::{Http, mcp, reply},
    *,
};
use crate::client::{Owner, SHEPRD, oauth::ReturnPage};
use secrecy::ExposeSecret;
use std::{
    thread,
    time::{Duration, Instant},
};

/// Shows no links and has no logo, as a new app would.
const PLAIN: Owner = Owner {
    name: "Other",
    keyring: "org.example.other",
    keyring_label: "Other's MCP servers",
    signed: false,
    gateway: "other-gateway",
    scheme: None,
    logo: None,
    client_metadata: None,
};
static OTHER: Owner = PLAIN;
static LINKED: Owner = Owner {
    name: "Linked",
    scheme: Some("linked"),
    ..PLAIN
};

fn config(owner: &'static Owner, root: &tempfile::TempDir) -> Config {
    let cfg = Config::of(owner, root.path().join(owner.gateway));
    cfg.edit(|s| {
        s.allow_plaintext = true;
        Ok(())
    })
    .unwrap();
    cfg
}

fn query(url: &str, name: &str) -> String {
    url::Url::parse(url)
        .unwrap()
        .query_pairs()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.into_owned())
        .unwrap()
}

#[test]
fn an_app_signs_in_under_its_own_name_and_keeps_it_from_sheprd() {
    let http = Http::new(|request| {
        let base = format!("http://{}", request.headers["host"]);
        match request.path() {
            "/protected" => reply(
                200,
                json!({"resource":format!("{base}/mcp"),"authorization_servers":[base]}),
            ),
            "/.well-known/oauth-authorization-server" => reply(
                200,
                json!({
                    "issuer": base,
                    "authorization_endpoint": format!("{base}/auth"),
                    "token_endpoint": format!("{base}/token"),
                    "registration_endpoint": format!("{base}/register"),
                    // Only Sheprd has a document to offer.
                    "client_id_metadata_document_supported": true,
                }),
            ),
            "/register" => {
                assert_eq!(request.json()["client_name"], "Other");
                reply(200, json!({"client_id":"registered"}))
            }
            "/token" => reply(200, json!({"access_token":"granted","expires_in":1200})),
            _ if request.headers.contains_key("authorization") => mcp(request, "found"),
            _ => {
                let mut refused = reply(401, json!({}));
                refused.headers =
                    format!("WWW-Authenticate: Bearer resource_metadata=\"{base}/protected\"\r\n");
                refused
            }
        }
    });
    let root = tempfile::tempdir().unwrap();
    let (cfg, sheprd) = (config(&OTHER, &root), config(&SHEPRD, &root));
    let mut r = remote();
    r.server.url = Some(http.url("/mcp"));
    r.server.auth = Auth::Oauth;
    r.server.client_id = None;
    let r = cfg.put(None, r).unwrap();

    let pending = cfg.start_sign_in(&r).unwrap();
    let url = pending.authorize_url().to_owned();
    assert_eq!(query(&url, "client_id"), "registered");
    let callback = format!(
        "{}?state={}&code=test",
        query(&url, "redirect_uri"),
        query(&url, "state")
    );
    let browser = thread::spawn(move || {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .proxy(None)
            .timeout_global(Some(Duration::from_secs(5)))
            .build()
            .into();
        let mut page = agent.get(callback).call().unwrap();
        page.body_mut().read_to_string().unwrap()
    });
    let start = Instant::now();
    cfg.finish_sign_in(&r, pending, || start.elapsed() > Duration::from_secs(5))
        .unwrap();
    let page = browser.join().unwrap();
    assert!(page.contains("return to Other."), "{page}");
    assert!(!page.to_lowercase().contains("sheprd") && !page.contains("<a "));

    let saved = cfg.vault().unwrap().1;
    assert_eq!(saved[&r.key().unwrap()].bearer().expose_secret(), "granted");
    assert!(sheprd.vault().unwrap().1.is_empty());
    assert!(sheprd.read().unwrap().servers.is_empty());
    let entries = [&SHEPRD, &OTHER].map(credentials::entry);
    assert_ne!(entries[0].service, entries[1].service);
}

#[test]
fn an_app_with_links_of_its_own_offers_only_those() {
    let page = ReturnPage::of(&LINKED);
    assert!(page.opens("linked://mcp?server=1"));
    assert!(!page.opens("sheprd://mcp?server=1"));
    assert!(!page.opens("linkedin://x"));
}
