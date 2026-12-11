//! The loopback callback: a sign-in the browser answers twice still finishes.

use super::spawn_mock_server;
use crate::{SavedCredential, oauth};
use secrecy::ExposeSecret;
use serde_json::json;
use std::{
    io::{Read, Write},
    net::TcpStream,
    sync::{Arc, Mutex},
};

/// Sends one browser request for `path_and_query` to the loopback listener.
fn visit(redirect_uri: &str, query: &str) {
    let url = url::Url::parse(redirect_uri).unwrap();
    let mut stream = TcpStream::connect(("127.0.0.1", url.port().unwrap())).unwrap();
    let request = format!(
        "GET {}?{query} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n",
        url.path()
    );
    stream.write_all(request.as_bytes()).unwrap();
    let mut reply = String::new();
    let _ = stream.read_to_string(&mut reply);
}

#[test]
fn code_after_an_error_redirect_still_signs_in() {
    let base = Arc::new(Mutex::new(String::new()));
    let own = Arc::clone(&base);
    let url = spawn_mock_server(move |_, path, _| {
        let own = own.lock().unwrap().clone();
        let reply = match path {
            "/.well-known/oauth-protected-resource" => {
                json!({ "authorization_servers": [own], "scopes_supported": ["read"] })
            }
            "/.well-known/oauth-authorization-server" => json!({
                "authorization_endpoint": format!("{own}/auth"),
                "token_endpoint": format!("{own}/token"),
                "registration_endpoint": format!("{own}/register"),
            }),
            "/register" => json!({ "client_id": "client-1" }),
            "/token" => json!({ "access_token": "signed-in", "expires_in": 3600 }),
            _ => return (404, "application/json", "{}".to_owned()),
        };
        (200, "application/json", reply.to_string())
    });
    *base.lock().unwrap() = url.clone();

    let pending = oauth::start(&url, true, None).unwrap();
    let authorize = url::Url::parse(&pending.authorize_url).unwrap();
    let param = |name: &str| {
        authorize
            .query_pairs()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.into_owned())
            .unwrap()
    };
    let (redirect_uri, state) = (param("redirect_uri"), param("state"));
    let browser = std::thread::spawn(move || {
        // As Ory does when its login step runs twice: an error, then the code.
        visit(
            &redirect_uri,
            &format!("error=request_forbidden&state={state}"),
        );
        visit(&redirect_uri, &format!("code=the-code&state={state}"));
    });

    let credential = pending.wait_and_exchange(|| false).unwrap();
    browser.join().unwrap();
    let SavedCredential::OAuth { access_token, .. } = credential else {
        panic!("expected an OAuth credential");
    };
    assert_eq!(access_token.expose_secret(), "signed-in");
}
