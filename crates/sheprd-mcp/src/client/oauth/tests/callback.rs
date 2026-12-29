//! The loopback listener: where it listens, and what it accepts.
use super::*;
use crate::client::oauth::callback::{Callback, handle};
use std::net::Ipv6Addr;

#[test]
fn incomplete_browser_request_never_exchanges_a_partial_code() -> std::io::Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let mut browser = TcpStream::connect(listener.local_addr()?)?;
    let (mut stream, _) = listener.accept()?;
    stream.set_nonblocking(true)?;
    browser.write_all(b"GET /callback?state=known&code=partial")?;
    browser.shutdown(std::net::Shutdown::Write)?;
    let expected = Expected {
        state: "known".into(),
        issuer: None,
        issuer_required: false,
    };
    assert!(matches!(
        handle(&mut stream, "/callback", &expected, &ReturnPage::default()),
        Ok(Callback::Ignored)
    ));
    Ok(())
}

#[test]
fn only_plain_loopback_addresses_with_a_port_are_accepted() {
    for url in [
        CALLBACK_URL,
        "http://localhost:8080/oauth/done",
        "http://127.0.0.1:80/",
        "http://localhost:3000",
    ] {
        assert!(validate_callback_url(url).is_ok(), "{url}");
    }
    for url in [
        "",
        "https://127.0.0.1:8080/callback",
        "http://127.0.0.1/callback",
        "http://127.0.0.1:0/callback",
        "http://127.0.0.1:70000/callback",
        "http://127.0.0.1:+80/callback",
        "http://0.0.0.0:8080/callback",
        "http://127.1:8080/callback",
        "http://[::1]:8080/callback",
        "http://example.org:8080/callback",
        "http://localhost.example.org:8080/callback",
        "http://me@localhost:8080/callback",
        "http://localhost:8080@example.org/callback",
        "http://localhost:8080\\@example.org/callback",
        "http://localhost:8080/callback?x=1",
        "http://localhost:8080/callback#x",
        "http://localhost:8080/call back",
    ] {
        assert!(
            matches!(validate_callback_url(url), Err(Error::InvalidCallback)),
            "{url}"
        );
    }
}

#[test]
fn a_busy_port_is_named_before_any_request_is_sent() {
    let site = usual(json!({}));
    let busy = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = busy.local_addr().unwrap().port();
    for host in ["127.0.0.1", "localhost"] {
        let app = App {
            callback_url: Some(format!("http://{host}:{port}/callback")),
            ..App::default()
        };
        let error = crate::client::oauth::sign_in(&site.mcp(), &app, None).unwrap_err();
        assert!(matches!(error, Error::CallbackBusy(p) if p == port));
        assert!(error.to_string().contains(&port.to_string()));
    }
    assert!(site.lines().is_empty());
}

#[test]
fn localhost_answers_on_both_loopback_addresses_at_its_own_path() {
    let site = usual(json!({}));
    let callback = app("mine")
        .callback_url
        .unwrap()
        .replace("127.0.0.1", "localhost")
        .replace("/callback", "/oauth/done");
    let app = App {
        callback_url: Some(callback.clone()),
        ..app("mine")
    };
    let pending = sign_in(&site.mcp(), &app, None).unwrap();
    let params = params(&pending);
    assert_eq!(params["redirect_uri"], callback);
    let port = url::Url::parse(&callback).unwrap().port().unwrap();
    // Machines without IPv6 have nothing to listen on there.
    let address = if TcpListener::bind((Ipv6Addr::LOCALHOST, 0)).is_ok() {
        "[::1]"
    } else {
        "127.0.0.1"
    };
    let target = format!("{address}:{port}");
    let state = params["state"].clone();
    let browser = std::thread::spawn(move || {
        ["/callback", "/oauth/done/x", "/oauth/done"].map(|path| {
            let mut stream = TcpStream::connect(&target).unwrap();
            write!(stream, "GET {path}?code=c&state={state} HTTP/1.1\r\n\r\n").unwrap();
            let mut page = String::new();
            let _ = stream.read_to_string(&mut page);
            page.split(' ').nth(1).unwrap_or("").to_owned()
        })
    });
    pending.wait_and_exchange(|| false).unwrap();
    assert_eq!(browser.join().unwrap(), ["404", "404", "200"]);
    assert_eq!(site.sent("POST /token").form()["redirect_uri"], callback);
}

#[test]
fn another_issuer_is_refused_before_its_words_are_shown() {
    let required = json!({ "authorization_response_iss_parameter_supported": true });
    let cases = [
        (json!({}), "code=c&iss=https%3A%2F%2Fevil.example", false),
        (
            json!({}),
            "error=evil_words&iss=https%3A%2F%2Fevil.example",
            false,
        ),
        (required.clone(), "code=c", false),
        (required.clone(), "error=evil_words", false),
        (json!({}), "code=c", true),
        (required.clone(), "code=c&iss=BASE", true),
        (json!({}), "code=c&iss=BASE", true),
        (json!({}), "code=c&iss=BASE%2F", false),
    ];
    for (extra, query, accepted) in cases {
        let site = usual(extra);
        let pending = sign_in(&site.mcp(), &app("mine"), None).unwrap();
        let result = finish(pending, &query.replace("BASE", &encode(&site.base)));
        assert_eq!(result.is_ok(), accepted, "{query}");
        assert_eq!(site.lines().contains(&"POST /token".to_owned()), accepted);
        if let Err(error) = result {
            let message = message(error);
            assert!(!message.contains("evil"), "{message}");
        }
    }
    let site = usual(required);
    let pending = sign_in(&site.mcp(), &app("mine"), None).unwrap();
    let query = format!(
        "error=access_denied&error_description=No%0A%E2%80%AEway&iss={}",
        encode(&site.base)
    );
    let error = finish(pending, &query).unwrap_err();
    assert_eq!(message(error), "access_denied: Noway");
}
