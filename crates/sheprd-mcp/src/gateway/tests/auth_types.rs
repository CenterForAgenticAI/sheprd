//! What may carry a secret, and how secret headers and URL parameters travel.
#[cfg(unix)]
use super::http::{Http, mcp, reply};
use super::*;
use crate::client::ClientAuth;
#[cfg(unix)]
use secrecy::SecretString;

#[cfg(unix)]
pub(super) fn config(root: &tempfile::TempDir) -> Config {
    let cfg = Config::at(root.path().join("settings"));
    cfg.edit(|s| {
        s.allow_plaintext = true;
        Ok(())
    })
    .unwrap();
    cfg
}
#[cfg(unix)]
pub(super) fn keys(headers: &[(&str, &str)], params: &[(&str, &str)]) -> Keys {
    let map = |values: &[(&str, &str)]| {
        values
            .iter()
            .map(|(name, value)| ((*name).to_owned(), SecretString::from(*value)))
            .collect()
    };
    Keys {
        headers: map(headers),
        params: map(params),
    }
}
fn names(all: &[&str]) -> Vec<String> {
    all.iter().map(|name| (*name).to_owned()).collect()
}

#[test]
fn headers_the_transport_owns_cannot_carry_secrets() {
    for name in ["Authorization", "X-Api-Key", "DD_API_KEY", "Cookie", "a.b"] {
        assert!(valid_header(name), "{name}");
    }
    for name in [
        "",
        "two words",
        "X-Clé",
        "X:Y",
        "new\nline",
        &"x".repeat(65),
        "HOST",
        "content-type",
        "Content-Length",
        "Accept",
        "accept-encoding",
        "Connection",
        "Transfer-Encoding",
        "TE",
        "Upgrade",
        "Trailer",
        "Mcp-Session-Id",
        "MCP-Protocol-Version",
        "Last-Event-ID",
        "Proxy-Authorization",
        "User-Agent",
    ] {
        assert!(!valid_header(name), "{name}");
    }
}

#[test]
fn parameter_names_that_hold_secrets_are_recognised() {
    for name in [
        "key",
        "KEY",
        "apikey",
        "api_key",
        "x-api-key",
        "tavilyApiKey",
        "token",
        "access_token",
        "accessToken",
        "auth",
        "secret",
        "client_secret",
        "password",
        "sig",
        "X-Amz-Signature",
        "key2",
    ] {
        assert!(secret_param(name), "{name}");
    }
    for name in [
        "",
        "keyword",
        "monkey",
        "key_id",
        "project_ref",
        "tokens_limit",
        "max_tokens",
        "author",
        "design",
        "read_only",
    ] {
        assert!(!secret_param(name), "{name}");
    }
}

#[test]
fn each_authentication_accepts_only_its_own_settings() {
    type Edit = fn(&mut Server);
    let header: Edit = |s| {
        s.auth = Auth::Header;
        s.header = Some("X-Key".into());
    };
    let oauth: Edit = |s| {
        s.auth = Auth::Oauth;
        s.client_id = Some("client".into());
    };
    let app: Edit = |s| {
        s.auth = Auth::ClientCredentials;
        s.client_id = Some("client".into());
        s.app.client_auth = ClientAuth::Basic;
    };
    let valid: &[(Edit, Edit)] = &[
        (header, |_| {}),
        (header, |s| s.header = Some("Authorization".into())),
        (header, |s| s.headers = names(&["X-Other"])),
        (header, |s| {
            s.header = None;
            s.params = names(&["key"]);
        }),
        // Only the forms refuse it: a file holding one must stay readable.
        (header, |s| {
            s.url = Some("https://example.org/mcp?token=x".into())
        }),
        (oauth, |_| {}),
        (oauth, |s| {
            s.client_id = None;
            s.app.scope = Some("read write:all".into());
        }),
        (oauth, |s| {
            s.app.client_auth = ClientAuth::Post;
            s.app.callback_url = Some("http://localhost:4000/callback".into());
            s.app.authorization_endpoint = Some("https://example.org/auth?tenant=a".into());
            s.app.token_endpoint = Some("https://example.org/token".into());
        }),
        (app, |_| {}),
        (app, |s| {
            s.app.token_endpoint = Some("https://example.org/token".into())
        }),
    ];
    let invalid: &[(Edit, Edit)] = &[
        (header, |s| s.header = None),
        (header, |s| s.header = Some("Host".into())),
        (header, |s| s.headers = names(&["x-key"])),
        (header, |s| s.params = names(&["key", "key"])),
        (header, |s| s.params = names(&["two words"])),
        (header, |s| s.params = names(&[""])),
        (header, |s| s.params = vec!["x".repeat(65)]),
        (header, |s| {
            s.url = Some("https://example.org/mcp?a=1&key=x".into());
            s.params = names(&["key"]);
        }),
        (header, |s| {
            s.headers = (0..16).map(|i| format!("X-{i}")).collect()
        }),
        (header, |s| s.app.scope = Some("read".into())),
        (header, |s| s.auth = Auth::Bearer),
        (header, |s| s.auth = Auth::None),
        (header, |s| {
            s.url = None;
            s.command = Some("/bin/sh".into());
        }),
        (oauth, |s| s.params = names(&["key"])),
        (oauth, |s| s.auth = Auth::Bearer),
        (oauth, |s| {
            s.client_id = None;
            s.app.client_auth = ClientAuth::Basic;
        }),
        (oauth, |s| {
            s.client_id = None;
            s.app.callback_url = Some("http://localhost:4000/callback".into());
        }),
        (oauth, |s| {
            s.app.token_endpoint = Some("https://example.org/token".into())
        }),
        (oauth, |s| s.app.scope = Some("two  spaces".into())),
        (oauth, |s| s.app.scope = Some("quo\"te".into())),
        (app, |s| s.client_id = None),
        (app, |s| s.client_id = Some(" ".into())),
        (app, |s| s.app.client_auth = ClientAuth::None),
        (app, |s| {
            s.app.callback_url = Some("http://localhost:4000/callback".into())
        }),
        (app, |s| {
            s.app.token_endpoint = Some("http://example.org/token".into())
        }),
    ];
    for (all, expected) in [(valid, true), (invalid, false)] {
        for (i, (base, edit)) in all.iter().enumerate() {
            let mut server = remote().server;
            base(&mut server);
            edit(&mut server);
            assert_eq!(server.validate().is_ok(), expected, "{i}: {server:?}");
        }
    }
    for callback in [
        "https://localhost:4000/callback",
        "http://example.org:4000/callback",
        "http://192.168.1.2:4000/callback",
        "http://localhost/callback",
        "http://localhost:0/callback",
        "http://localhost:4000/callback?a=1",
        "http://localhost:4000/callback#a",
        "http://me@localhost:4000/callback",
        "http://127.1:4000/callback",
    ] {
        let mut server = remote().server;
        oauth(&mut server);
        server.app.callback_url = Some(callback.into());
        assert!(server.validate().is_err(), "{callback}");
    }
}

#[test]
fn an_unused_client_id_does_not_keep_old_settings_from_loading() {
    for auth in [Auth::None, Auth::Bearer, Auth::Header] {
        let server = Server {
            name: "old".into(),
            url: Some("https://a.example/mcp".into()),
            auth,
            header: (auth == Auth::Header).then(|| "X-Key".into()),
            client_id: Some("left-over".into()),
            ..Server::default()
        };
        assert!(server.validate().is_ok(), "{auth:?}");
    }
}

#[test]
fn servers_without_the_new_settings_keep_their_binding_and_file() {
    use base64::Engine as _;
    use sha2::{Digest, Sha256};
    let file = r#"
        [[mcp.servers]]
        id = "6f0f5a2e-1c8c-4c1b-9d5c-0a4e3f6b7c8d"
        [mcp.servers.server]
        name = "issues"
        url = "https://example.org/mcp"
        auth = "header"
        header = "X-Key"
        enabled = true
    "#;
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("mcp.toml"), file).unwrap();
    let cfg = Config::at(root.path().into());
    let r = cfg.read().unwrap().find("issues").unwrap().clone();
    // What named the saved credential before these settings existed.
    let bytes = r#"["https://example.org/mcp",null,[],{},[],false,"header","X-Key",null]"#;
    let binding =
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(bytes.as_bytes()));
    assert_eq!(r.server.binding().unwrap(), binding);
    let json = serde_json::to_string(&r).unwrap();
    for field in ["headers", "params", "app"] {
        assert!(!json.contains(&format!("\"{field}\"")));
    }
    let mut next = r.clone();
    next.server.params = names(&["key"]);
    assert_ne!(next.server.binding().unwrap(), binding);
    let next = cfg.put(Some(&r), next).unwrap();
    assert_eq!(cfg.read().unwrap().find("issues").unwrap(), &next);
}

#[cfg(unix)]
#[test]
fn every_secret_header_and_parameter_is_sent_and_never_repeated() {
    use std::sync::{Arc, Mutex};
    let text = Arc::new(Mutex::new("pong".to_owned()));
    let answer = text.clone();
    let http = Http::new(move |request| mcp(request, &answer.lock().unwrap()));
    let root = tempfile::tempdir().unwrap();
    let cfg = config(&root);
    let mut r = remote();
    r.server.url = Some(http.url("/mcp?region=eu"));
    r.server.auth = Auth::Header;
    r.server.header = Some("Authorization".into());
    r.server.headers = names(&["DD-App-Key"]);
    r.server.params = names(&["api_key", "sig"]);
    let r = cfg.put(None, r).unwrap();
    assert!(!cfg.signed_in(&r).unwrap());
    let all = [
        ("Authorization", "Basic header-one"),
        ("DD-App-Key", "header-two"),
    ];
    cfg.save_keys(&r, keys(&all, &[("api_key", "a b&c=é+"), ("sig", "s/1")]))
        .unwrap();
    assert!(cfg.signed_in(&r).unwrap());
    let saved = std::fs::read_to_string(cfg.path()).unwrap();
    for secret in ["header-one", "header-two", "a b&c", "s/1"] {
        assert!(!saved.contains(secret));
    }

    let host = Host::new(cfg);
    let mut handler = host.handler("codex".into(), root.path().into());
    let mut call = || {
        handler
            .call_value(Call {
                name: "issues__search".into(),
                arguments: Default::default(),
                client: None,
            })
            .unwrap()
    };
    assert_eq!(call()["content"][0]["text"], "pong");
    let seen = http.seen("/mcp");
    assert_eq!(seen.len(), 4);
    for request in &seen {
        assert_eq!(request.headers["authorization"], "Basic header-one");
        assert_eq!(request.headers["dd-app-key"], "header-two");
        assert_eq!(
            request.target,
            "/mcp?region=eu&api%5Fkey=a%20b%26c%3D%C3%A9%2B&sig=s%2F1"
        );
    }
    for echoed in [
        "Basic header-one",
        "token header-one was used",
        "header-two",
        "a b&c=é+",
        "/mcp?api_key=a%20b%26c%3D%C3%A9%2B",
    ] {
        *text.lock().unwrap() = echoed.into();
        let refused = call();
        assert_eq!(refused["isError"], true, "{echoed}");
        assert!(!refused.to_string().contains(echoed));
    }
}

#[cfg(unix)]
#[test]
fn a_failed_request_never_shows_the_url_it_used() {
    let http = Http::new(|_| reply(500, json!({})));
    let root = tempfile::tempdir().unwrap();
    let cfg = config(&root);
    let mut r = remote();
    r.server.url = Some(http.url("/mcp"));
    r.server.auth = Auth::Header;
    r.server.params = names(&["key"]);
    let r = cfg.put(None, r).unwrap();
    cfg.save_keys(&r, keys(&[], &[("key", "hidden-value")]))
        .unwrap();
    let host = Host::new(cfg);
    let connect = || host.with(&r, root.path().into(), |_| Ok(())).unwrap_err();
    let refused = connect();
    // Nothing listens there any more.
    drop(http);
    for error in [refused, connect()] {
        let mut text = format!("{error:?}");
        let mut source: Option<&dyn std::error::Error> = Some(&error);
        while let Some(error) = source {
            text.push_str(&error.to_string());
            source = error.source();
        }
        assert!(!text.contains("hidden-value"), "{text}");
    }
}

#[cfg(unix)]
#[test]
fn values_are_checked_against_the_names_they_belong_to() {
    let root = tempfile::tempdir().unwrap();
    let cfg = config(&root);
    let mut one = remote();
    one.server.auth = Auth::Header;
    one.server.header = Some("X-Key".into());
    let one = cfg.put(None, one).unwrap();
    let stored = |r: &Record| {
        use secrecy::ExposeSecret;
        let (_, vault) = cfg.vault().unwrap();
        vault[&r.key().unwrap()].bearer().expose_secret().to_owned()
    };
    // One header keeps the plain value older versions wrote and read.
    cfg.save_secret(&one, SecretString::from("first")).unwrap();
    assert_eq!(stored(&one), "first");
    cfg.save_keys(&one, keys(&[("X-Key", "second")], &[]))
        .unwrap();
    assert_eq!(stored(&one), "second");

    let mut many = remote();
    many.server.name = "many".into();
    many.server.auth = Auth::Header;
    many.server.headers = names(&["X-Key"]);
    many.server.params = names(&["key"]);
    let many = cfg.put(None, many).unwrap();
    assert!(matches!(
        cfg.save_secret(&many, SecretString::from("plain")),
        Err(Error::Invalid)
    ));
    for wrong in [
        keys(&[("X-Key", "a")], &[]),
        keys(&[("X-Key", "a")], &[("other", "b")]),
        keys(&[("X-Key", "a"), ("X-More", "c")], &[("key", "b")]),
        keys(&[("X-Key", "a\r\nX-Other: b")], &[("key", "b")]),
        keys(&[("X-Key", "a")], &[("key", "b\n")]),
        keys(&[("X-Key", " ")], &[("key", "b")]),
        keys(&[("X-Key", &"a".repeat(8193))], &[("key", "b")]),
    ] {
        assert!(cfg.save_keys(&many, wrong).is_err());
        assert!(!cfg.signed_in(&many).unwrap());
    }
    let right = || keys(&[("X-Key", "a")], &[("key", "é")]);
    let mut bearer = remote();
    bearer.server.name = "bearer".into();
    bearer.server.auth = Auth::Bearer;
    let bearer = cfg.put(None, bearer).unwrap();
    assert!(cfg.save_keys(&bearer, Keys::default()).is_err());
    cfg.edit(|s| {
        s.unapproved_local.insert(many.id);
        Ok(())
    })
    .unwrap();
    assert!(matches!(cfg.save_keys(&many, right()), Err(Error::Changed)));
    cfg.edit(|s| {
        s.unapproved_local.clear();
        Ok(())
    })
    .unwrap();
    cfg.save_keys(&many, right()).unwrap();
    assert_eq!(
        stored(&many),
        r#"{"headers":{"X-Key":"a"},"params":{"key":"é"}}"#
    );
}

#[test]
fn imports_take_names_and_leave_every_value_behind() {
    use serde_json::json;
    let import = |entry: serde_json::Value| import::server("issues", &entry).unwrap();
    let url = "https://example.org/mcp";
    let server = import(json!({"url":url,"headers":{"X-Key":"hidden","X-Org":"hidden"}})).unwrap();
    assert_eq!(server.auth, Auth::Header);
    assert_eq!(
        server.secret_headers().collect::<Vec<_>>(),
        ["X-Key", "X-Org"]
    );
    assert!(!serde_json::to_string(&server).unwrap().contains("hidden"));

    for entry in [
        json!({"url":url,"headers":{"authorization":"bearer hidden"}}),
        json!({"url":url,"http_headers":{"Authorization":"Bearer hidden"}}),
        json!({"url":url,"bearer_token_env_var":"TOKEN"}),
    ] {
        let server = import(entry).unwrap();
        assert_eq!(server.auth, Auth::Bearer);
        assert!(server.header.is_none() && server.headers.is_empty());
    }
    let basic = import(json!({"url":url,"headers":{"Authorization":"Basic hidden"}})).unwrap();
    assert_eq!(
        (basic.auth, basic.header.as_deref()),
        (Auth::Header, Some("Authorization"))
    );
    let named = import(json!({"url":url,"env_http_headers":{"X-Key":"VARIABLE"}})).unwrap();
    assert_eq!(named.header.as_deref(), Some("X-Key"));

    let query = format!("{url}?region=e%20u&api_key=hidden&flag");
    let server = import(json!({"url":query,"headers":{}})).unwrap();
    assert_eq!(server.auth, Auth::Header);
    assert_eq!(server.params, ["api_key"]);
    assert_eq!(
        server.url.as_deref(),
        Some("https://example.org/mcp?region=e%20u&flag")
    );
    let plain = import(json!({"url":url})).unwrap();
    assert_eq!(plain.auth, Auth::Oauth);

    for skipped in [
        json!({"url":url,"env":{"A":"b"}}),
        json!({"url":url,"headers":{"Host":"a"}}),
        json!({"url":url,"headers":{"X-Key":"a","Accept":"b"}}),
        json!({"url":url,"headers":"X-Key"}),
        json!({"command":"tool","headers":{"X-Key":"a"}}),
    ] {
        assert!(import(skipped.clone()).is_none(), "{skipped}");
    }
}
