//! An app other than Sheprd with servers of its own.
use super::{
    http::{Http, mcp, reply},
    *,
};
use crate::client::{
    Owner, SHEPRD, SavedCredential,
    oauth::{self, ReturnPage},
};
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

/// No request for `path` names Sheprd, and at least one names the app.
fn says_other(http: &Http, path: &str) {
    let seen = http.seen(path);
    let agents: Vec<_> = (seen.iter())
        .filter_map(|asked| asked.headers.get("user-agent"))
        .collect();
    assert!(agents.iter().any(|a| a.starts_with("other/")), "{agents:?}");
    assert!(!agents.iter().any(|a| a.contains("sheprd")), "{agents:?}");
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
    assert!(cfg.sign_out(&r).unwrap().is_none());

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
    for path in [
        "/mcp",
        "/protected",
        "/.well-known/oauth-authorization-server",
    ] {
        says_other(&http, path);
    }
    // Forgotten here first, then by the service.
    let signed_in = cfg.sign_out(&r).unwrap().unwrap();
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

/// A renewal under way would leave new tokens that nobody revokes.
#[test]
fn signing_out_waits_for_a_renewal_and_ends_what_it_got() {
    let (asked, renewing) = std::sync::mpsc::channel();
    let (go, wait) = std::sync::mpsc::channel::<()>();
    let http = Http::new(move |request| {
        if request.path() == "/token" {
            asked.send(()).unwrap();
            wait.recv().unwrap();
        }
        reply(
            200,
            json!({"access_token":"newer","refresh_token":"newer-again","expires_in":1200}),
        )
    });
    let root = tempfile::tempdir().unwrap();
    let cfg = config(&OTHER, &root);
    let mut r = remote();
    r.server.url = Some(http.url("/mcp"));
    r.server.auth = Auth::Oauth;
    let r = cfg.put(None, r).unwrap();
    let old = json!({
        "kind": "o_auth", "access_token": "old", "refresh_token": "old-again",
        "expires_at": "2020-01-01T00:00:00Z", "client_id": "app",
        "token_endpoint": http.url("/token"), "api_url": http.url("/mcp"),
        "client": { "revocation_endpoint": http.url("/revoke") },
    });
    let (store, mut vault) = cfg.vault().unwrap();
    vault.insert(r.key().unwrap(), serde_json::from_value(old).unwrap());
    cfg.persist(store, vault).unwrap();

    thread::scope(|scope| {
        let renewal = scope.spawn(|| cfg.credential(&r, None).map(|_| ()));
        renewing.recv_timeout(Duration::from_secs(20)).unwrap();
        let out = scope.spawn(|| cfg.sign_out(&r).unwrap().unwrap());
        // Long enough to have taken the old tokens, had it not waited.
        thread::sleep(Duration::from_millis(200));
        assert!(!out.is_finished());
        go.send(()).unwrap();
        renewal.join().unwrap().unwrap();
        assert!(out.join().unwrap().revoke().unwrap());
    });
    assert!(cfg.all_signed_in().unwrap().is_empty());
    let revoked = http.seen("/revoke");
    let tokens: Vec<_> = revoked.iter().map(|r| r.form()["token"].clone()).collect();
    assert_eq!(tokens, ["newer-again", "newer"]);
}

/// Also where the app signs in as itself, and before it sends a secret.
#[test]
fn a_server_is_told_the_app_s_name_wherever_it_is_asked() {
    let http = Http::new(|request| {
        let base = format!("http://{}", request.headers["host"]);
        match request.path() {
            "/.well-known/oauth-authorization-server" => reply(
                200,
                json!({
                    "issuer": base,
                    "authorization_endpoint": format!("{base}/auth"),
                    "token_endpoint": format!("{base}/token"),
                }),
            ),
            "/token" => reply(200, json!({"access_token":"granted"})),
            _ => reply(401, json!({})),
        }
    });
    let root = tempfile::tempdir().unwrap();
    let cfg = config(&OTHER, &root);
    let mut r = remote();
    r.server.url = Some(http.url("/mcp"));
    r.server.auth = Auth::ClientCredentials;
    r.server.client_id = Some("app".into());
    r.server.app.client_auth = oauth::ClientAuth::Post;
    let r = cfg.put(None, r).unwrap();
    cfg.save_client_secret(&r, "private".to_owned().into())
        .unwrap();
    let found = cfg.find_secret_address(&r).unwrap();
    cfg.confirm_secret_address(&r, &found.token_endpoint)
        .unwrap();
    cfg.credential(&r, None).unwrap();
    let names: Vec<_> = (http.seen("/mcp").iter())
        .filter(|asked| !asked.body.is_empty())
        .map(|asked| asked.json()["params"]["clientInfo"]["name"].clone())
        .collect();
    assert_eq!(names, ["other", "other"]);
    says_other(&http, "/mcp");
    says_other(&http, "/.well-known/oauth-authorization-server");
}

/// What the MCP server says of it later is not asked, and a client secret goes
/// only to the token endpoint the person confirmed.
#[test]
fn a_token_is_revoked_only_where_it_was_issued() {
    let http = Http::new(|_| reply(200, json!({})));
    let told = |revocation_endpoint: &str, secret: Option<&str>| {
        let mut saved = json!({
            "kind": "o_auth", "access_token": "granted",
            "client_id": "app", "token_endpoint": http.url("/token"),
            "client": { "revocation_endpoint": revocation_endpoint },
        });
        if let Some(secret) = secret {
            saved["client"]["auth"] = "post".into();
            saved["client"]["secret"] = secret.into();
        }
        let saved = serde_json::from_value(saved).unwrap();
        oauth::revoke(&http.url("/mcp"), &saved).unwrap()
    };
    assert!(!told("http://127.0.0.1:9/revoke", None));
    assert!(!told(&http.url("/revoke"), Some("private")));
    assert!(http.seen("/revoke").is_empty() && http.seen("/mcp").is_empty());
    assert!(told(&http.url("/revoke"), None));
    assert_eq!(http.seen("/revoke").len(), 1);
}

/// A server that takes tokens back elsewhere than it issues them is not told.
#[test]
fn a_sign_in_keeps_no_other_place_to_be_revoked_at() {
    let http = Http::new(|request| {
        let base = format!("http://{}", request.headers["host"]);
        match request.path() {
            "/.well-known/oauth-authorization-server" => reply(
                200,
                json!({
                    "issuer": base,
                    "authorization_endpoint": format!("{base}/auth"),
                    "token_endpoint": format!("{base}/token"),
                    "registration_endpoint": format!("{base}/register"),
                    "revocation_endpoint": "http://127.0.0.1:9/revoke",
                }),
            ),
            "/register" => reply(200, json!({"client_id":"registered"})),
            "/token" => reply(200, json!({"access_token":"granted"})),
            "/auth" => {
                let mut back = reply(302, json!({}));
                back.headers = format!(
                    "Location: {}?state={}&code=test\r\n",
                    query(&format!("{base}{}", request.target), "redirect_uri"),
                    query(&format!("{base}{}", request.target), "state"),
                );
                back
            }
            _ => reply(401, json!({})),
        }
    });
    let pending =
        oauth::sign_in_for(&OTHER, &http.url("/mcp"), &oauth::App::default(), None).unwrap();
    let oauth::Headless::SignedIn(saved) = pending.sign_in_headless(false).unwrap() else {
        panic!("not signed in");
    };
    let SavedCredential::OAuth { client, .. } = *saved else {
        panic!("not a browser sign-in");
    };
    assert_eq!(client.revocation_endpoint, None);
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
    use sheprd_credentials::Error as Kept;
    for (error, says) in [
        (Kept::Permissions, "private file"),
        (
            Kept::Io(std::io::ErrorKind::NotFound.into()),
            "private file",
        ),
        (Kept::Policy, "no safe place"),
        (Kept::Unsupported, "no safe place"),
    ] {
        let said = Error::from(error).told(&OTHER);
        assert!(said.starts_with("Other ") && said.contains(says), "{said}");
        for sheprds in ["GH_TOKEN", "GitHub", "allow_plaintext", "nlock"] {
            assert!(!said.contains(sheprds), "{said}");
        }
    }
}

#[test]
fn an_app_with_links_of_its_own_offers_only_those() {
    let page = ReturnPage::of(&LINKED);
    assert!(page.opens("linked://mcp?server=1"));
    assert!(!page.opens("sheprd://mcp?server=1"));
    assert!(!page.opens("linkedin://x"));
}
