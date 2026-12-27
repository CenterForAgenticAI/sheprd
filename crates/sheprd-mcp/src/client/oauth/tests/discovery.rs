//! Which documents are read, which are trusted, and what is asked for.
use super::*;

#[test]
fn challenge_found_with_a_post_names_the_metadata_and_scopes() {
    let site = Site::new(|base, request| match request.line.as_str() {
        "GET /mcp" => (405, String::new(), String::new()),
        "POST /mcp" => (
            401,
            format!(
                "WWW-Authenticate: Basic realm=\"a, b\"\r\n\
                 WWW-Authenticate: Bearer realm=\"x, y\", scope=\"files:read\", resource_metadata=\"{base}/about?v=1\"\r\n"
            ),
            String::new(),
        ),
        "GET /about?v=1" => ok(json!({
            "resource": format!("{base}/mcp"),
            "authorization_servers": [format!("{base}/tenant")],
            "scopes_supported": ["everything"],
        })),
        "GET /tenant/.well-known/openid-configuration" => ok(described(
            &format!("{base}/tenant"),
            json!({ "scopes_supported": ["openid", "offline_access"] }),
        )),
        "POST /tenant/register" => ok(json!({ "client_id": "registered" })),
        _ => missing(),
    });
    // The endpoint's own query belongs to MCP requests, not to its identity.
    let pending = sign_in(&format!("{}?project=1", site.mcp()), &App::default(), None).unwrap();
    let params = params(&pending);
    assert_eq!(params["resource"], site.mcp());
    assert_eq!(params["scope"], "files:read offline_access");
    assert_eq!(params["client_id"], "registered");
    assert!(
        site.sent("POST /mcp")
            .body
            .contains("\"method\":\"initialize\"")
    );
    assert_eq!(
        site.lines(),
        [
            "GET /mcp",
            "POST /mcp",
            "GET /about?v=1",
            "GET /.well-known/oauth-authorization-server/tenant",
            "GET /.well-known/openid-configuration/tenant",
            "GET /tenant/.well-known/openid-configuration",
            "POST /tenant/register",
        ]
    );
}

#[test]
fn the_root_document_may_name_the_whole_origin() {
    let site = Site::new(|base, request| match request.line.as_str() {
        "GET /.well-known/oauth-protected-resource" => ok(json!({
            "resource": format!("{base}/"), "authorization_servers": [base],
        })),
        "GET /.well-known/openid-configuration" => ok(described(base, json!({}))),
        "POST /register" => ok(json!({ "client_id": "registered" })),
        _ => missing(),
    });
    let pending = sign_in(&site.mcp(), &App::default(), None).unwrap();
    assert_eq!(params(&pending)["resource"], site.mcp());
    // Nobody named a scope, so the server decides.
    assert!(!params(&pending).contains_key("scope"));
    let registration: Value = serde_json::from_str(&site.sent("POST /register").body).unwrap();
    assert!(registration.get("scope").is_none());
    assert_eq!(registration["application_type"], "native");
}

#[test]
fn documents_about_another_server_are_refused() {
    let try_with = |resource: &'static str, issuer: &'static str| {
        let site = Site::new(move |base, request| match request.line.as_str() {
            "GET /.well-known/oauth-protected-resource/mcp" => ok(json!({
                "resource": format!("{base}{resource}"), "authorization_servers": [base],
            })),
            "GET /.well-known/oauth-authorization-server" => {
                ok(described(&format!("{base}{issuer}"), json!({})))
            }
            _ => missing(),
        });
        message(sign_in(&site.mcp(), &app("mine"), None).unwrap_err())
    };
    for resource in ["", "/", "/mcp/", "/other", "/mcp?x=1"] {
        assert!(
            try_with(resource, "").contains("another address"),
            "{resource}"
        );
    }
    for issuer in ["/", "/tenant"] {
        assert!(
            try_with("/mcp", issuer).contains("another issuer"),
            "{issuer}"
        );
    }
}

#[test]
fn servers_without_resource_metadata_sign_in_at_their_own_origin() {
    // Unknown paths are guarded, redirected to a login page, or a web page.
    for unknown in [
        (404, String::new(), String::new()),
        (401, String::new(), String::new()),
        (302, "Location: /login\r\n".to_owned(), String::new()),
        (200, String::new(), "<!doctype html>".to_owned()),
        (200, String::new(), "{\"error\":\"unknown\"}".to_owned()),
    ] {
        let answer = unknown.clone();
        let with_metadata = Site::new(move |base, request| match request.line.as_str() {
            "GET /.well-known/oauth-authorization-server" => {
                // The usual spelling from Python servers.
                let mut document = described(base, json!({}));
                document["issuer"] = format!("{base}/").into();
                ok(document)
            }
            _ => answer.clone(),
        });
        let pending = sign_in(&with_metadata.mcp(), &app("mine"), None).unwrap();
        let expected = format!("{}/auth?", with_metadata.base);
        assert!(pending.authorize_url.starts_with(&expected));

        let bare = Site::new(move |_, request| match request.line.as_str() {
            "POST /register" => ok(json!({ "client_id": "registered" })),
            "POST /token" => ok(json!({ "access_token": "access" })),
            _ => unknown.clone(),
        });
        let pending = sign_in(&bare.mcp(), &App::default(), None).unwrap();
        let expected = format!("{}/authorize?", bare.base);
        assert!(pending.authorize_url.starts_with(&expected));
        finish(pending, "code=c").unwrap();
    }
}

#[test]
fn a_failing_server_is_not_guessed_around() {
    for path in [
        "GET /.well-known/oauth-protected-resource/mcp",
        "GET /.well-known/oauth-protected-resource",
        "GET /.well-known/oauth-authorization-server",
    ] {
        for status in [500, 503, 429] {
            let site = Site::new(move |_, request| {
                if request.line == path {
                    (status, String::new(), String::new())
                } else {
                    missing()
                }
            });
            let error = sign_in(&site.mcp(), &app("mine"), None).unwrap_err();
            assert!(matches!(error, Error::Status(s) if s == status));
            assert_eq!(site.lines().last().unwrap(), path);
        }
        // The connection drops instead of answering.
        let dropped = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", dropped.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in dropped.incoming().flatten() {
                match read(&stream) {
                    Some(request) if request.line != path => {
                        let _ = write!(
                            &stream,
                            "HTTP/1.1 404 X\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        );
                    }
                    _ => {}
                }
            }
        });
        let error = sign_in(&format!("{base}/mcp"), &app("mine"), None).unwrap_err();
        assert!(matches!(error, Error::Transport(_)), "{error:?}");
    }
}

#[test]
fn scopes_come_from_the_app_then_the_server_and_always_include_step_up() {
    let ask = |supported: Value, own: Option<&str>, step_up| {
        let site = usual(json!({ "scopes_supported": supported }));
        let app = App {
            scope: own.map(str::to_owned),
            ..app("mine")
        };
        params(&sign_in(&site.mcp(), &app, step_up).unwrap())["scope"].clone()
    };
    let offline = || json!(["offline_access"]);
    assert_eq!(ask(json!([]), None, None), "read write");
    assert_eq!(ask(offline(), None, None), "read write offline_access");
    assert_eq!(ask(offline(), Some(" a  b "), None), "a b");
    assert_eq!(ask(offline(), Some("a b"), Some("b c")), "a b c");
    assert_eq!(ask(json!([]), None, Some("admin read")), "read write admin");
}

#[test]
fn client_ids_are_chosen_in_order() {
    let supported = json!({ "client_id_metadata_document_supported": true });
    let site = usual(supported.clone());
    let id = |app: &App| params(&sign_in(&site.mcp(), app, None).unwrap())["client_id"].clone();
    assert_eq!(id(&app("mine")), "mine");
    assert_eq!(id(&App::default()), CLIENT_METADATA_URL);
    // The published document does not list this callback, so register it.
    let other = App {
        client_id: None,
        callback_url: app("x").callback_url.map(|url| format!("{url}/mine")),
        ..App::default()
    };
    assert_eq!(id(&other), "registered");
    assert_eq!(id(&App::default()), CLIENT_METADATA_URL);
    // Review services register first.
    let found = metadata(&site.mcp(), &site.base, "read".into(), true).unwrap();
    let pending = start(found.clone(), &site.mcp(), true, None).unwrap();
    assert_eq!(params(&pending)["client_id"], "registered");
    let unregistered = OAuthMetadata {
        registration_endpoint: None,
        ..found
    };
    let pending = start(unregistered.clone(), &site.mcp(), true, None).unwrap();
    assert_eq!(params(&pending)["client_id"], CLIENT_METADATA_URL);
    let neither = OAuthMetadata {
        client_metadata_document: false,
        ..unregistered
    };
    assert!(matches!(
        start(neither, &site.mcp(), true, None),
        Err(Error::ClientIdRequired)
    ));
    let closed = usual(json!({ "registration_endpoint": format!("{}/none", site.base) }));
    // Another loopback port is another server, never contacted.
    assert!(sign_in(&closed.mcp(), &App::default(), None).is_err());
    assert!(!site.lines().contains(&"POST /none".to_owned()));
}

#[test]
fn a_server_without_s256_is_refused() {
    let site = usual(json!({ "code_challenge_methods_supported": ["plain"] }));
    let error = sign_in(&site.mcp(), &app("mine"), None).unwrap_err();
    assert!(message(error).contains("S256"));
    let site = usual(json!({ "code_challenge_methods_supported": ["plain", "S256"] }));
    assert!(sign_in(&site.mcp(), &app("mine"), None).is_ok());
}

#[test]
fn both_endpoints_skip_discovery_and_one_is_an_error() {
    let site = usual(json!({}));
    let mut app = App {
        authorization_endpoint: Some(format!("{}/auth/?tenant=a", site.base)),
        token_endpoint: Some(format!("{}/token", site.base)),
        ..app("mine")
    };
    let pending = sign_in(&site.mcp(), &app, None).unwrap();
    let expected = format!("{}/auth/?tenant=a&response_type=code&", site.base);
    assert!(pending.authorize_url.starts_with(&expected));
    // Nothing named an issuer, so one in the callback has no meaning.
    finish(pending, "code=c&iss=https%3A%2F%2Felsewhere.example").unwrap();
    assert_eq!(site.lines(), ["POST /token"]);
    app.client_id = None;
    app.callback_url = None;
    assert!(matches!(
        sign_in(&site.mcp(), &app, None),
        Err(Error::ClientIdRequired)
    ));
    app.token_endpoint = None;
    assert!(message(sign_in(&site.mcp(), &app, None).unwrap_err()).contains("both"));
    assert_eq!(site.lines(), ["POST /token"]);
}
