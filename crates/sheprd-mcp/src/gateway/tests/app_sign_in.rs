//! A person's own OAuth app: signing in as itself, keeping its secret, and
//! asking for more scopes.
use crate::client::{ClientAuth, SavedCredential};
use crate::gateway::tests::{
    auth_types::config,
    http::{Http, Reply, Request, mcp, reply},
    *,
};
use secrecy::{ExposeSecret, SecretString};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

fn app(http: &Http, auth: Auth) -> Record {
    let mut r = remote();
    r.server.url = Some(http.url("/mcp"));
    r.server.auth = auth;
    r.server.client_id = Some("my-app".into());
    r.server.app.client_auth = ClientAuth::Post;
    r.server.app.token_endpoint = Some(http.url("/token"));
    if auth == Auth::Oauth {
        r.server.app.authorization_endpoint = Some(http.url("/auth"));
        // Tests run side by side, so none may use the usual fixed port.
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        r.server.app.callback_url = Some(format!("http://127.0.0.1:{port}/callback"));
    }
    r
}
fn secret(value: &str) -> SecretString {
    SecretString::from(value)
}
fn token(name: &str) -> Reply {
    reply(200, json!({"access_token":name,"expires_in":1200}))
}
// A listing can return before OAuth and discovery finish. Like a subscribed
// client, ask again only when the gateway announces a change.
fn assert_search_available(handler: &mut impl Handler) {
    let start = Instant::now();
    loop {
        let revision = handler.tools_revision();
        let tools = handler.tools();
        if !tools.is_empty() {
            assert_eq!(tools.len(), 1);
            assert_eq!(tools[0].name, "issues__search");
            return;
        }
        while handler.tools_revision() == revision {
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "no tool discovery notification"
            );
            thread::sleep(Duration::from_millis(10));
        }
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "search was not discovered"
        );
    }
}

fn call(handler: &mut impl Handler) -> serde_json::Value {
    handler
        .call_value(Call {
            name: "issues__search".into(),
            arguments: Default::default(),
            client: None,
        })
        .unwrap()
}
fn sign_in(cfg: &Config, r: &Record) -> Result<url::Url> {
    // Another test may hold the port `app` picked for a moment.
    let start = Instant::now();
    let pending = loop {
        match cfg.start_sign_in(r) {
            Err(Error::Client(crate::client::Error::CallbackBusy(_)))
                if start.elapsed() < Duration::from_secs(5) =>
            {
                thread::sleep(Duration::from_millis(20));
            }
            result => break result?,
        }
    };
    let authorize = url::Url::parse(pending.authorize_url()).unwrap();
    let state = query(&authorize, "state").unwrap();
    let callback = format!(
        "{}?state={state}&code=test",
        query(&authorize, "redirect_uri").unwrap()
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
    let result = cfg.finish_sign_in(r, pending, || start.elapsed() > Duration::from_secs(5));
    let page = browser.join().unwrap();
    assert!(page.contains(&r.server.name));
    assert!(page.contains(&format!("sheprd://mcp?server={}", r.id)));
    assert!(!page.contains("my-secret") && !page.contains(&state));
    result.map(|()| authorize)
}
fn query(url: &url::Url, name: &str) -> Option<String> {
    url.query_pairs()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.into_owned())
}

#[test]
fn an_app_signs_in_as_itself_and_replaces_a_rejected_token_once_per_request() {
    let minted = Arc::new(AtomicUsize::new(0));
    let refuse_all = Arc::new(AtomicBool::new(false));
    let (count, refuse) = (minted.clone(), refuse_all.clone());
    let http = Http::new(move |request| {
        if request.path() == "/token" {
            return token(&format!(
                "token-{}",
                count.fetch_add(1, Ordering::Relaxed) + 1
            ));
        }
        let first = request.headers["authorization"] == "Bearer token-1";
        let calling = request.json()["method"] == "tools/call";
        if refuse.load(Ordering::Relaxed) || (first && calling) {
            return reply(401, json!({}));
        }
        mcp(request, "my-secret is not my-secre")
    });
    let root = tempfile::tempdir().unwrap();
    let cfg = config(&root);
    let mut r = app(&http, Auth::ClientCredentials);
    r.server.app.scope = Some("read".into());
    let r = cfg.put(None, r).unwrap();
    assert!(cfg.needs_client_secret(&r).unwrap() && !cfg.signed_in(&r).unwrap());
    assert!(matches!(
        cfg.credential(&r, None),
        Err(Error::NeedsClientSecret)
    ));
    assert!(cfg.save_secret(&r, secret("my-secret")).is_err());
    cfg.save_client_secret(&r, secret("my-secret")).unwrap();
    assert!(!cfg.needs_client_secret(&r).unwrap() && cfg.signed_in(&r).unwrap());
    assert!(
        !std::fs::read_to_string(cfg.path())
            .unwrap()
            .contains("my-secret")
    );

    let host = Host::new(cfg.clone());
    let mut handler = host.handler("codex".into(), root.path().into());
    assert_search_available(&mut handler);
    // The second token works, but the reply repeats the client secret.
    let refused = call(&mut handler);
    assert_eq!(refused["isError"], true);
    assert!(!refused.to_string().contains("my-secret"));
    assert_eq!(minted.load(Ordering::Relaxed), 2);
    let form = http.seen("/token")[0].form();
    assert_eq!(form["grant_type"], "client_credentials");
    assert_eq!(form["client_id"], "my-app");
    assert_eq!(form["client_secret"], "my-secret");
    assert_eq!(form["scope"], "read");

    // The saved token serves later connections.
    let other = Host::new(cfg.clone());
    other.with(&r, root.path().into(), |_| Ok(())).unwrap();
    assert_eq!(minted.load(Ordering::Relaxed), 2);

    refuse_all.store(true, Ordering::Relaxed);
    let before = http.seen("/mcp").len();
    let refused = Host::new(cfg.clone()).with(&r, root.path().into(), |_| Ok(()));
    assert!(refused.is_err());
    assert_eq!(minted.load(Ordering::Relaxed), 3);
    assert_eq!(http.seen("/mcp").len(), before + 2);

    // A replaced secret must prove itself.
    cfg.save_client_secret(&r, secret("newer")).unwrap();
    cfg.credential(&r, None).unwrap();
    assert_eq!(http.seen("/token")[3].form()["client_secret"], "newer");
    cfg.forget(&r).unwrap();
    assert!(!cfg.signed_in(&r).unwrap());
    assert!(cfg.vault().unwrap().1.is_empty());
}

/// Discovery is the MCP server's word, so a secret goes only where the person
/// agreed, and nowhere else until they type it again.
#[test]
fn a_client_secret_goes_only_to_the_endpoint_the_person_confirmed() {
    for auth in [Auth::ClientCredentials, Auth::Oauth] {
        let moved = Arc::new(AtomicBool::new(false));
        let elsewhere = moved.clone();
        let http = Http::new(move |request| {
            let origin = format!("http://{}", request.headers["host"]);
            let token_path = if elsewhere.load(Ordering::Relaxed) {
                "/other"
            } else {
                "/token"
            };
            match request.path() {
                "/token" | "/other" => token("issued"),
                "/mcp" => reply(401, json!({})),
                "/.well-known/oauth-authorization-server" => reply(
                    200,
                    json!({
                        "issuer": origin,
                        "authorization_endpoint": format!("{origin}/auth"),
                        "token_endpoint": format!("{origin}{token_path}"),
                        "code_challenge_methods_supported": ["S256"],
                    }),
                ),
                _ => reply(404, json!({})),
            }
        });
        let root = tempfile::tempdir().unwrap();
        let cfg = config(&root);
        let mut r = app(&http, auth);
        r.server.app.authorization_endpoint = None;
        r.server.app.token_endpoint = None;
        let r = cfg.put(None, r).unwrap();
        let connect = || {
            if auth == Auth::Oauth {
                sign_in(&cfg, &r).map(|_| ())
            } else {
                // Only a token that was never issued asks for a new one.
                let (store, mut vault) = cfg.vault().unwrap();
                vault.remove(&r.key().unwrap());
                cfg.persist(store, vault).unwrap();
                cfg.credential(&r, None).map(|_| ())
            }
        };
        let unconfirmed = || {
            assert!(cfg.needs_secret_address(&r).unwrap() && !cfg.signed_in(&r).unwrap());
            assert!(matches!(
                connect(),
                Err(Error::Client(crate::client::Error::SecretUnconfirmed))
            ));
        };
        cfg.save_client_secret(&r, secret("my-secret")).unwrap();
        unconfirmed();
        let found = cfg.find_secret_address(&r).unwrap();
        assert_eq!(found.token_endpoint, http.url("/token"));
        assert_eq!(
            found.authorization_endpoint,
            (auth == Auth::Oauth).then(|| http.url("/auth"))
        );
        assert!(http.seen("/token").is_empty());
        cfg.confirm_secret_address(&r, &found.token_endpoint)
            .unwrap();
        assert!(!cfg.needs_secret_address(&r).unwrap());
        // Another address cannot replace the confirmed one.
        assert!(cfg.confirm_secret_address(&r, &http.url("/other")).is_err());
        connect().unwrap();
        connect().unwrap();
        assert_eq!(http.seen("/token").len(), 2);

        moved.store(true, Ordering::Relaxed);
        assert!(matches!(
            connect(),
            Err(Error::Client(crate::client::Error::SignInMoved))
        ));
        assert!(http.seen("/other").is_empty());

        cfg.save_client_secret(&r, secret("my-secret")).unwrap();
        if auth == Auth::ClientCredentials {
            unconfirmed();
        }
        assert!(cfg.needs_secret_address(&r).unwrap());
        assert!(http.seen("/other").is_empty());
        cfg.confirm_secret_address(&r, &http.url("/other")).unwrap();
        connect().unwrap();
        assert_eq!(http.seen("/other").len(), 1);
    }
}

/// Renewing a sign-in sends the secret too, to the address it came from.
#[test]
fn a_replaced_secret_waits_for_an_answer_before_it_renews_a_sign_in() {
    let http = Http::new(|request| {
        let origin = format!("http://{}", request.headers["host"]);
        match request.path() {
            "/token" => reply(
                200,
                json!({"access_token":"issued","expires_in":1200,"refresh_token":"refresh"}),
            ),
            "/mcp" => reply(401, json!({})),
            "/.well-known/oauth-authorization-server" => reply(
                200,
                json!({
                    "issuer": origin,
                    "authorization_endpoint": format!("{origin}/auth"),
                    "token_endpoint": format!("{origin}/token"),
                    "code_challenge_methods_supported": ["S256"],
                }),
            ),
            _ => reply(404, json!({})),
        }
    });
    let root = tempfile::tempdir().unwrap();
    let cfg = config(&root);
    let mut r = app(&http, Auth::Oauth);
    r.server.app.authorization_endpoint = None;
    r.server.app.token_endpoint = None;
    let r = cfg.put(None, r).unwrap();
    let confirm = |path| cfg.confirm_secret_address(&r, &http.url(path)).unwrap();
    cfg.save_client_secret(&r, secret("my-secret")).unwrap();
    confirm("/token");
    sign_in(&cfg, &r).unwrap();
    let used = cfg.credential(&r, None).unwrap().unwrap();
    let renew = || cfg.credential(&r, Some(TokenId::of(&used)));
    assert_eq!(http.seen("/token").len(), 1);

    cfg.save_client_secret(&r, secret("newer")).unwrap();
    assert!(!cfg.signed_in(&r).unwrap());
    for refused in [cfg.credential(&r, None), renew()] {
        assert!(matches!(
            refused,
            Err(Error::Client(crate::client::Error::SecretUnconfirmed))
        ));
    }
    // An answer for another address does not cover the old sign-in.
    confirm("/other");
    assert!(!cfg.signed_in(&r).unwrap());
    assert!(matches!(renew(), Err(Error::SignIn)));
    assert_eq!(http.seen("/token").len(), 1);

    cfg.save_client_secret(&r, secret("newer")).unwrap();
    confirm("/token");
    assert!(cfg.signed_in(&r).unwrap());
    renew().unwrap();
    let sent = http.seen("/token");
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[1].form()["grant_type"], "refresh_token");
    assert_eq!(sent[1].form()["client_secret"], "newer");
}

#[test]
fn an_expired_app_token_is_replaced_by_one_caller_only() {
    let http = Http::new(|_| {
        thread::sleep(Duration::from_millis(100));
        token("fresh")
    });
    let root = tempfile::tempdir().unwrap();
    let cfg = config(&root);
    let r = cfg.put(None, app(&http, Auth::ClientCredentials)).unwrap();
    cfg.save_client_secret(&r, secret("my-secret")).unwrap();
    let mut old = cfg.credential(&r, None).unwrap().unwrap();
    let SavedCredential::OAuth {
        access_token,
        expires_at,
        ..
    } = &mut old
    else {
        panic!("an app's token is an OAuth token");
    };
    *access_token = secret("old");
    *expires_at = Some(chrono::Utc::now() - chrono::Duration::minutes(1));
    let (store, mut vault) = cfg.vault().unwrap();
    vault.insert(r.key().unwrap(), old);
    cfg.persist(store, vault).unwrap();
    let callers = [0, 1].map(|_| {
        let (cfg, r) = (cfg.clone(), r.clone());
        thread::spawn(move || cfg.credential(&r, None).unwrap().unwrap())
    });
    for caller in callers {
        assert_eq!(caller.join().unwrap().bearer().expose_secret(), "fresh");
    }
    assert_eq!(http.seen("/token").len(), 2);
}

#[test]
fn a_network_failure_never_asks_for_another_secret() {
    let status = Arc::new(AtomicUsize::new(401));
    let answer = status.clone();
    let http = Http::new(move |_| reply(answer.load(Ordering::Relaxed) as u16, json!({})));
    let root = tempfile::tempdir().unwrap();
    let cfg = config(&root);
    let r = cfg.put(None, app(&http, Auth::ClientCredentials)).unwrap();
    cfg.save_client_secret(&r, secret("my-secret")).unwrap();
    assert!(matches!(
        cfg.credential(&r, None),
        Err(Error::ClientRefused)
    ));
    status.store(503, Ordering::Relaxed);
    let unavailable = cfg.credential(&r, None).unwrap_err();
    drop(http);
    let unreachable = cfg.credential(&r, None).unwrap_err();
    for error in [unavailable, unreachable] {
        assert!(matches!(error, Error::Client(_)), "{error:?}");
        assert!(!error.to_string().to_lowercase().contains("sign in again"));
        assert!(!format!("{error:?}").contains("my-secret"));
    }
    assert!(cfg.signed_in(&r).unwrap());
}

#[test]
fn signing_out_while_an_app_signs_in_discards_the_token() {
    let root = tempfile::tempdir().unwrap();
    let cfg = config(&root);
    let other = cfg.clone();
    let http = Http::new(move |_| {
        let settings = other.read().unwrap();
        other.forget(settings.find("issues").unwrap()).unwrap();
        token("late")
    });
    let r = cfg.put(None, app(&http, Auth::ClientCredentials)).unwrap();
    cfg.save_client_secret(&r, secret("my-secret")).unwrap();
    assert!(matches!(cfg.credential(&r, None), Err(Error::Changed)));
    assert!(cfg.vault().unwrap().1.is_empty());
}

#[test]
fn a_client_secret_outlives_edits_that_keep_the_client_and_nothing_else() {
    let http = Http::new(|_| token("access"));
    let root = tempfile::tempdir().unwrap();
    let cfg = config(&root);
    let mut r = cfg.put(None, app(&http, Auth::Oauth)).unwrap();
    assert!(matches!(
        cfg.start_sign_in(&r),
        Err(Error::NeedsClientSecret)
    ));
    cfg.save_client_secret(&r, secret("my-secret")).unwrap();
    // The app is ready. The person still has to sign in.
    assert!(!cfg.needs_client_secret(&r).unwrap() && !cfg.signed_in(&r).unwrap());
    sign_in(&cfg, &r).unwrap();
    assert!(cfg.signed_in(&r).unwrap());
    assert_eq!(http.seen("/token")[0].form()["client_secret"], "my-secret");

    // A new secret reaches the next refresh, not only the next sign-in.
    cfg.save_client_secret(&r, secret("rotated")).unwrap();
    let (_, vault) = cfg.vault().unwrap();
    assert!(
        matches!(&vault[&r.key().unwrap()], SavedCredential::OAuth { client, .. }
            if client.secret.as_ref().is_some_and(|s| s.expose_secret() == "rotated"))
    );

    cfg.forget(&r).unwrap();
    assert!(!cfg.signed_in(&r).unwrap() && !cfg.needs_client_secret(&r).unwrap());
    sign_in(&cfg, &r).unwrap();
    let edits: [fn(&mut Server); 2] = [
        |s| s.app.scope = Some("read".into()),
        |s| s.app.callback_url = Some("http://localhost:4999/other".into()),
    ];
    for edit in edits {
        let mut next = r.clone();
        edit(&mut next.server);
        r = cfg.put(Some(&r), next).unwrap();
        assert!(
            !cfg.signed_in(&r).unwrap(),
            "the old scopes no longer count"
        );
        assert!(!cfg.needs_client_secret(&r).unwrap());
        assert_eq!(cfg.vault().unwrap().1.len(), 1);
    }
    let edits: [fn(&mut Server); 4] = [
        |s| s.client_id = Some("another".into()),
        |s| s.app.client_auth = ClientAuth::Basic,
        |s| s.url = Some("https://example.org/mcp".into()),
        |s| s.app.token_endpoint = Some("https://example.org/token".into()),
    ];
    for edit in edits {
        cfg.save_client_secret(&r, secret("my-secret")).unwrap();
        let mut next = r.clone();
        edit(&mut next.server);
        r = cfg.put(Some(&r), next).unwrap();
        assert!(cfg.needs_client_secret(&r).unwrap());
        assert!(cfg.vault().unwrap().1.is_empty());
    }
    cfg.save_client_secret(&r, secret("my-secret")).unwrap();
    let mut removed = r.clone();
    removed.deleted = true;
    cfg.edit(|s| s.put(Some(&r), removed)).unwrap();
    assert!(cfg.vault().unwrap().1.is_empty());
}

#[test]
fn moving_a_sign_in_here_keeps_the_secret_typed_here() {
    let http = Http::new(|_| token("access"));
    let root = tempfile::tempdir().unwrap();
    let cfg = config(&root);
    let mut r = app(&http, Auth::Oauth);
    r.shared = true;
    r.home = "original".into();
    cfg.edit(|s| {
        s.member = "local".into();
        s.fleet = "fleet".into();
        s.sync = true;
        s.put(None, r)
    })
    .unwrap();
    let r = cfg.read().unwrap().find("issues").unwrap().clone();
    cfg.save_client_secret(&r, secret("my-secret")).unwrap();
    sign_in(&cfg, &r).unwrap();
    let moved = cfg.read().unwrap().find("issues").unwrap().clone();
    assert_eq!(moved.home, "local");
    assert!(cfg.signed_in(&moved).unwrap() && !cfg.needs_client_secret(&moved).unwrap());
    let grant = cfg.grant("fleet", &moved.key().unwrap(), None).unwrap();
    assert!(!serde_json::to_string(&grant).unwrap().contains("my-secret"));
    // Another computer takes the sign-in over. The secret stays typed here.
    let mut taken = moved.clone();
    taken.home = "other".into();
    taken.writer = "other".into();
    taken.version += 1;
    cfg.edit(|s| s.merge(vec![taken])).unwrap();
    let taken = cfg.read().unwrap().find("issues").unwrap().clone();
    assert!(!cfg.signed_in(&taken).unwrap() && !cfg.needs_client_secret(&taken).unwrap());
}

#[test]
fn a_server_that_needs_more_access_gets_one_more_sign_in() {
    let granted = Arc::new(Mutex::new("read"));
    let scope = granted.clone();
    let http = Http::new(move |request: &Request| {
        if request.path() == "/token" {
            let body = json!({"access_token":"access","expires_in":1200,"refresh_token":"refresh","scope":*scope.lock().unwrap()});
            return reply(200, body);
        }
        if request.json()["method"] == "tools/call" {
            let mut refused = reply(403, json!({}));
            refused.headers =
                "WWW-Authenticate: Bearer error=\"insufficient_scope\", scope=\"write\"\r\n".into();
            return refused;
        }
        mcp(request, "unused")
    });
    let root = tempfile::tempdir().unwrap();
    let cfg = config(&root);
    let mut r = app(&http, Auth::Oauth);
    r.server.app.scope = Some("read".into());
    let r = cfg.put(None, r).unwrap();
    cfg.save_client_secret(&r, secret("my-secret")).unwrap();
    let authorize = sign_in(&cfg, &r).unwrap();
    assert_eq!(query(&authorize, "scope").as_deref(), Some("read"));

    let host = Host::new(cfg.clone());
    let mut handler = host.handler("codex".into(), root.path().into());
    let refused = call(&mut handler);
    assert!(refused.to_string().contains(&Error::MoreAccess.to_string()));
    assert!(!cfg.signed_in(&r).unwrap());
    assert!(cfg.needs_access(&r).unwrap());
    // The token still lists tools, and a renewed one still needs more access.
    assert_search_available(&mut handler);
    let used = cfg.credential(&r, None).unwrap().unwrap();
    cfg.credential(&r, Some(TokenId::of(&used))).unwrap();
    assert!(!cfg.signed_in(&r).unwrap());

    // This sign-in asks for both, and the server grants no more than before.
    let authorize = sign_in(&cfg, &r).unwrap();
    assert_eq!(query(&authorize, "scope").as_deref(), Some("read write"));
    assert!(cfg.signed_in(&r).unwrap());
    let used = cfg.credential(&r, None).unwrap().unwrap();
    cfg.credential(&r, Some(TokenId::of(&used))).unwrap();
    let refused = call(&mut handler);
    assert!(
        refused
            .to_string()
            .contains(&Error::AccessDenied.to_string())
    );
    assert!(cfg.signed_in(&r).unwrap());
}
