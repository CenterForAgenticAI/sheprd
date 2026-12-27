//! Client secrets, and the requests that carry them.
use super::*;
use crate::client::Client;

const ID: &str = "my app:1";
const SECRET: &str = "p+ss w%rd:é&x";

fn secret_app(auth: ClientAuth) -> App {
    App {
        client_secret: Some(SecretString::from(SECRET)),
        client_auth: auth,
        ..app(ID)
    }
}

/// Checks that `request` proves the client the way `auth` says, and only so.
fn proves(request: &Request, auth: ClientAuth) {
    let form = request.form();
    let header = request.headers.get("authorization");
    match auth {
        ClientAuth::None => {
            assert_eq!(form["client_id"], ID);
            assert!(!form.contains_key("client_secret") && header.is_none());
        }
        ClientAuth::Post => {
            assert_eq!(form["client_id"], ID);
            assert_eq!(form["client_secret"], SECRET);
            assert!(header.is_none());
        }
        ClientAuth::Basic => {
            assert!(!form.contains_key("client_id") && !form.contains_key("client_secret"));
            let encoded = header.unwrap().strip_prefix("Basic ").unwrap();
            let pair = base64::engine::general_purpose::STANDARD
                .decode(encoded)
                .unwrap();
            assert_eq!(pair, b"my+app%3A1:p%2Bss+w%25rd%3A%C3%A9%26x");
        }
    }
}

fn parts(credential: &SavedCredential) -> (&Client, Option<&str>) {
    let SavedCredential::OAuth {
        client,
        refresh_token,
        ..
    } = credential
    else {
        panic!("expected an OAuth credential");
    };
    (
        client,
        refresh_token.as_ref().map(ExposeSecret::expose_secret),
    )
}

#[test]
fn an_app_proves_itself_at_exchange_and_refresh() {
    for auth in [ClientAuth::None, ClientAuth::Basic, ClientAuth::Post] {
        let site = usual(json!({}));
        let endpoint = format!("{}?project=1", site.mcp());
        let mut app = secret_app(auth);
        if auth != ClientAuth::None {
            assert!(matches!(
                sign_in(&endpoint, &app, None),
                Err(Error::SecretUnconfirmed)
            ));
            app.secret_endpoint = Some(format!("{}/token", site.base));
        }
        let pending = sign_in(&endpoint, &app, None).unwrap();
        assert!(!format!("{pending:?}").contains(SECRET));
        assert!(!pending.authorize_url.contains(&encode(SECRET)));
        let mut credential = finish(pending, "code=c").unwrap();
        proves(&site.sent("POST /token"), auth);
        if let SavedCredential::OAuth { client, .. } = &mut credential {
            assert_eq!(client.scope.as_deref(), Some("read write"));
            assert_eq!(client.secret.is_some(), auth != ClientAuth::None);
            client.step_up = Some("admin".into());
        }
        credential.bind(endpoint.clone());
        // Expiry sent as text still counts.
        assert!(credential.needs_refresh(chrono::Utc::now() + chrono::Duration::hours(1)));
        assert!(!credential.needs_refresh(chrono::Utc::now()));

        // The saved form is what a later run refreshes with.
        let saved = serde_json::to_string(&credential).unwrap();
        let credential: SavedCredential = serde_json::from_str(&saved).unwrap();
        let fresh = refresh(&credential, true, Some(&endpoint)).unwrap();
        let request = site.sent("POST /token");
        proves(&request, auth);
        assert_eq!(request.form()["grant_type"], "refresh_token");
        assert_eq!(request.form()["resource"], site.mcp());
        let (client, _) = parts(&fresh);
        assert_eq!(client.auth, auth);
        assert_eq!(client.step_up.as_deref(), Some("admin"));
        assert_eq!(client.scope.as_deref(), Some("read write"));
        assert_eq!(fresh.api_url(), Some(endpoint.as_str()));
        assert!(!format!("{fresh:?}").contains(SECRET));
    }
}

#[test]
fn registration_keeps_what_the_server_hands_back() {
    let cases = [
        // Methods the server supports, its answer, and what is used.
        (json!(["none"]), json!({}), "none", ClientAuth::None),
        (
            json!(["client_secret_post", "client_secret_basic"]),
            json!({ "client_secret": SECRET }),
            "client_secret_basic",
            ClientAuth::Basic,
        ),
        (
            json!(["client_secret_post"]),
            json!({ "client_secret": SECRET }),
            "client_secret_post",
            ClientAuth::Post,
        ),
        (
            json!([]),
            json!({ "client_secret": SECRET, "token_endpoint_auth_method": "client_secret_post" }),
            "none",
            ClientAuth::Post,
        ),
        (
            json!([]),
            json!({ "client_secret": SECRET }),
            "none",
            ClientAuth::Basic,
        ),
        (
            json!([]),
            json!({ "client_secret": SECRET, "token_endpoint_auth_method": "none" }),
            "none",
            ClientAuth::None,
        ),
    ];
    for (supported, mut answer, asked, auth) in cases {
        answer["client_id"] = ID.into();
        let site = Site::new(move |base, request| match request.line.as_str() {
            "GET /.well-known/oauth-authorization-server" => ok(described(
                base,
                json!({ "token_endpoint_auth_methods_supported": supported }),
            )),
            "POST /register" => ok(answer.clone()),
            "POST /token" => ok(json!({ "access_token": "access", "scope": "granted" })),
            _ => missing(),
        });
        let pending = sign_in(&site.mcp(), &App::default(), None).unwrap();
        let credential = finish(pending, "code=c").unwrap();
        let sent: Value = serde_json::from_str(&site.sent("POST /register").body).unwrap();
        assert_eq!(sent["token_endpoint_auth_method"], asked);
        proves(&site.sent("POST /token"), auth);
        let (client, _) = parts(&credential);
        assert_eq!(client.auth, auth);
        assert_eq!(client.scope.as_deref(), Some("granted"));
    }
}

#[test]
fn closed_registration_asks_for_a_client_id() {
    let site = Site::new(|base, request| match request.line.as_str() {
        "GET /.well-known/oauth-authorization-server" => ok(described(base, json!({}))),
        "POST /register" => (403, String::new(), String::new()),
        _ => missing(),
    });
    assert!(matches!(
        sign_in(&site.mcp(), &App::default(), None),
        Err(Error::ClientIdRequired)
    ));
}

#[test]
fn client_credentials_need_no_browser_or_registration() {
    for configured in [false, true] {
        for auth in [ClientAuth::Basic, ClientAuth::Post] {
            let site = usual(json!({ "authorization_endpoint": null }));
            let endpoint = format!("{}?project=1", site.mcp());
            let app = App {
                token_endpoint: configured.then(|| format!("{}/token", site.base)),
                secret_endpoint: (!configured).then(|| format!("{}/token", site.base)),
                ..secret_app(auth)
            };
            let credential = client_credentials(&endpoint, &app).unwrap();
            let request = site.sent("POST /token");
            proves(&request, auth);
            let form = request.form();
            assert_eq!(form["grant_type"], "client_credentials");
            assert_eq!(form["resource"], site.mcp());
            assert_eq!(
                form.get("scope").map(String::as_str),
                (!configured).then_some("read write")
            );
            assert_eq!(parts(&credential).1, None);
            assert_eq!(credential.api_url(), Some(endpoint.as_str()));
            assert!(!site.lines().contains(&"POST /register".to_owned()));
            assert_eq!(site.lines().len() == 1, configured);
        }
    }
    let site = usual(json!({}));
    for app in [
        secret_app(ClientAuth::None),
        App {
            client_id: None,
            ..secret_app(ClientAuth::Basic)
        },
        App {
            client_secret: None,
            ..secret_app(ClientAuth::Basic)
        },
    ] {
        assert!(client_credentials(&site.mcp(), &app).is_err());
    }
    assert!(site.lines().is_empty());
}

#[test]
fn secrets_go_only_to_the_token_endpoint() {
    let other = usual(json!({}));
    let target = other.base.clone();
    let site = Site::new(move |_, _| (307, format!("Location: {target}/token\r\n"), String::new()));
    let mut app = App {
        token_endpoint: Some(format!("{}/token", site.base)),
        ..secret_app(ClientAuth::Post)
    };
    assert!(matches!(
        client_credentials(&site.mcp(), &app),
        Err(Error::Status(307))
    ));
    // Another local service, and plain HTTP elsewhere.
    for url in [
        format!("{}/token", other.base),
        "http://example.org/token".into(),
    ] {
        app.token_endpoint = Some(url);
        let error = client_credentials(&site.mcp(), &app).unwrap_err();
        assert!(!format!("{error} {error:?}").contains(SECRET));
    }
    // Plain HTTP on the network pins every request to its own origin.
    app.token_endpoint = Some("https://auth.example.org/token".into());
    assert!(matches!(
        client_credentials("http://192.168.1.20:8123/mcp?x=1", &app),
        Err(Error::ForeignSignIn)
    ));
    assert_eq!(site.lines(), ["POST /token"]);
    assert!(other.lines().is_empty());
}

#[test]
fn an_error_sent_as_a_success_is_not_a_token() {
    let site = Site::new(|_, _| ok(json!({ "error": "bad_verification_code" })));
    let app = App {
        token_endpoint: Some(format!("{}/token", site.base)),
        ..secret_app(ClientAuth::Basic)
    };
    let error = client_credentials(&site.mcp(), &app).unwrap_err();
    assert!(message(error).ends_with("bad_verification_code"));
}
