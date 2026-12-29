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
    client: "other",
    settings: "Preferences",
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
                    "revocation_endpoint": format!("{base}/revoke"),
                    // Only Sheprd has a document to offer.
                    "client_id_metadata_document_supported": true,
                }),
            ),
            "/register" => {
                assert_eq!(request.json()["client_name"], "Other");
                reply(200, json!({"client_id":"registered"}))
            }
            "/token" => reply(
                200,
                json!({"access_token":"granted","refresh_token":"again","expires_in":1200}),
            ),
            "/revoke" => reply(200, json!({})),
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
    assert!(cfg.all_signed_in().unwrap().is_empty());
    assert!(cfg.sign_in_of(&r).unwrap().is_none());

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

    assert_eq!(
        cfg.all_signed_in().unwrap().into_iter().collect::<Vec<_>>(),
        [r.id]
    );
    assert_eq!(probe(&cfg, &r).unwrap().count, 1);
    for asked in http.seen("/mcp") {
        let message = asked.json();
        if message["method"] == "initialize" {
            assert_eq!(message["params"]["clientInfo"]["name"], "other");
        }
    }
    // Forgotten here first, then by the service.
    let signed_in = cfg.sign_in_of(&r).unwrap().unwrap();
    cfg.forget(&r).unwrap();
    assert!(cfg.all_signed_in().unwrap().is_empty());
    assert!(signed_in.revoke().unwrap());
    let revoked = http.seen("/revoke");
    let tokens: Vec<_> = revoked
        .iter()
        .map(|r| (r.form()["token"].clone(), r.form()["client_id"].clone()))
        .collect();
    assert_eq!(
        tokens,
        [
            ("again".to_owned(), "registered".to_owned()),
            ("granted".to_owned(), "registered".to_owned())
        ]
    );
}

/// What discovery says of where tokens go back is the MCP server's word.
#[test]
fn a_token_is_revoked_only_where_it_was_issued() {
    let http = Http::new(|request| {
        let base = format!("http://{}", request.headers["host"]);
        match request.path() {
            "/.well-known/oauth-authorization-server" => reply(
                200,
                json!({
                    "issuer": base,
                    "authorization_endpoint": format!("{base}/auth"),
                    "token_endpoint": format!("{base}/token"),
                    "revocation_endpoint": "http://127.0.0.1:9/revoke",
                }),
            ),
            "/mcp" => reply(401, json!({})),
            _ => reply(404, json!({})),
        }
    });
    let credential = |token_endpoint: String| {
        serde_json::from_value(json!({
            "kind": "o_auth", "access_token": "granted",
            "client_id": "app", "token_endpoint": token_endpoint,
        }))
    };
    for token_endpoint in [http.url("/token"), "https://elsewhere.example/token".into()] {
        let credential = credential(token_endpoint).unwrap();
        let told = crate::client::oauth::revoke(&OTHER, &http.url("/mcp"), &credential);
        assert!(!told.unwrap());
    }
}

#[test]
fn a_folder_too_deep_for_a_socket_still_has_a_gateway() {
    let http = Http::new(|request| mcp(request, "found"));
    let root = tempfile::tempdir().unwrap();
    let cfg = Config::of(&OTHER, root.path().join("deep".repeat(40)));
    let mut r = remote();
    r.server.url = Some(http.url("/mcp"));
    let r = cfg.put(None, r).unwrap();
    assert_eq!(probe(&cfg, &r).unwrap().count, 1);
}

#[test]
fn errors_name_the_app_s_own_settings() {
    let said = Error::SignIn.told(&OTHER);
    assert_eq!(said, "Sign in again in Preferences");
    assert_eq!(
        Error::SignIn.told(&SHEPRD),
        "Sign in again in Settings > MCP"
    );
    let said = Error::from(sheprd_credentials::Error::Policy).told(&OTHER);
    assert!(
        said.contains("Other") && !said.contains("GH_TOKEN"),
        "{said}"
    );
}

#[test]
fn an_app_with_links_of_its_own_offers_only_those() {
    let page = ReturnPage::of(&LINKED);
    assert!(page.opens("linked://mcp?server=1"));
    assert!(!page.opens("sheprd://mcp?server=1"));
    assert!(!page.opens("linkedin://x"));
}
