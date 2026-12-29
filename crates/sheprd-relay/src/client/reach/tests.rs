//! A relay whose name resolves to several addresses is reached at the
//! first that answers.

#![allow(clippy::unwrap_used)]

use super::*;
use std::sync::Mutex;

const ATTEMPT: Duration = Duration::from_millis(50);

fn addresses() -> [SocketAddr; 3] {
    [
        "[2001:db8::1]:443".parse().unwrap(),
        "192.0.2.1:443".parse().unwrap(),
        "192.0.2.2:443".parse().unwrap(),
    ]
}

#[tokio::test]
async fn an_address_that_fails_gives_way_to_the_next() {
    let [v6, v4, _] = addresses();
    let tried = Mutex::new(Vec::new());
    let reached = first_reachable(&addresses(), ATTEMPT, |address| {
        tried.lock().unwrap().push(address);
        async move {
            if address == v6 {
                Err(Error::NoQuic)
            } else {
                Ok(address)
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(reached, v4);
    // Nothing past the one that answered is tried.
    assert_eq!(*tried.lock().unwrap(), [v6, v4]);
}

#[tokio::test]
async fn an_address_that_never_answers_gives_way_to_the_next() {
    let [v6, v4, _] = addresses();
    let reached = first_reachable(&[v6, v4], ATTEMPT, |address| async move {
        if address == v6 {
            std::future::pending::<()>().await;
        }
        Ok(address)
    })
    .await
    .unwrap();
    assert_eq!(reached, v4);
}

#[tokio::test]
async fn the_last_address_failing_is_the_failure_reported() {
    let [_, _, last] = addresses();
    let failed = first_reachable(&addresses(), ATTEMPT, |address| async move {
        if address == last {
            Err::<(), _>(Error::InfoFormat)
        } else {
            Err(Error::NoQuic)
        }
    })
    .await;
    assert!(matches!(failed, Err(Error::InfoFormat)));
}

#[tokio::test]
async fn a_name_with_no_address_did_not_resolve() {
    let failed = first_reachable(&[], ATTEMPT, |_| async { Ok(()) }).await;
    assert!(matches!(failed, Err(Error::Resolve(_))));
}

#[test]
fn an_expected_pin_must_be_the_one_reported() {
    let reported = [1; 32];
    assert_eq!(trusted(reported, None).unwrap(), reported);
    assert_eq!(trusted(reported, Some(reported)).unwrap(), reported);
    assert!(matches!(
        trusted(reported, Some([2; 32])),
        Err(Error::PinMismatch)
    ));
}

#[test]
fn missing_listen_token_is_refused_before_dialing_quic() {
    let open = Info {
        cards: false,
        invitations: false,
        share_viewer: false,
        static_share_max_secs: None,
        install_links: false,
        webhooks: false,
        listen_token: false,
        protocol: 1,
        quic: None,
        refusal_notices: false,
        version: "0.1".into(),
        web: None,
        websocket: false,
    };
    assert!(check_listen_token(&open, false).is_ok());
    assert!(check_listen_token(&open, true).is_ok());

    let private = Info {
        listen_token: true,
        ..open
    };
    assert!(check_listen_token(&private, true).is_ok());
    assert!(matches!(
        check_listen_token(&private, false),
        Err(Error::ListenTokenRequired)
    ));
}

/// Answers every request with `info` as a relay's `/v1/info`.
async fn info_server(info: serde_json::Value) -> Endpoint {
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    let tcp = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = tcp.local_addr().unwrap();
    let body = info.to_string();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = tcp.accept().await {
            let _ = stream.read(&mut [0; 4096]).await;
            let answer = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(answer.as_bytes()).await;
        }
    });
    Endpoint::parse(&format!("http://{address}")).unwrap()
}

const PIN: Pin = [7; 32];

/// A relay on a network that drops UDP: the port it names never answers.
async fn blocked_relay(websocket: bool) -> (Endpoint, tokio::net::UdpSocket) {
    let silent = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let endpoint = info_server(serde_json::json!({
        "protocol": 1, "version": "0.1", "listen_token": false, "websocket": websocket,
        "quic": {
            "port": silent.local_addr().unwrap().port(),
            "pin": crate::endpoint::encode_pin(&PIN),
        },
    }))
    .await;
    (endpoint, silent)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_listener_uses_websockets_only_where_quic_gets_no_answer() {
    let (relay, _udp) = blocked_relay(true).await;
    let (quic_only, _udp2) = blocked_relay(false).await;
    // At once, as each waits for QUIC to give up.
    let (open, pinned, with_token, pinned_token, no_websocket) = tokio::join!(
        reach_listen_or_socket(&relay, None, false),
        reach_listen_or_socket(&relay, Some(PIN), false),
        reach_listen_or_socket(&relay, None, true),
        reach_listen_or_socket(&relay, Some(PIN), true),
        reach_listen_or_socket(&quic_only, None, false),
    );
    assert!(matches!(open, Ok(Reached::Socket(_))), "{open:?}");
    // Plain `http` protects neither a token nor a relay with a pin.
    for failed in [pinned, with_token, pinned_token, no_websocket] {
        assert!(matches!(failed, Err(Error::Connection(_))), "{failed:?}");
    }
    // A relay that names another certificate is not trusted either way.
    assert!(matches!(
        reach_listen_or_socket(&relay, Some([8; 32]), false).await,
        Err(Error::PinMismatch)
    ));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_relay_without_quic_is_listened_on_over_websockets_unless_pinned() {
    let info = |token: bool| {
        serde_json::json!({
            "protocol": 1, "version": "0.1", "listen_token": token,
            "websocket": true, "quic": null,
        })
    };
    let relay = info_server(info(false)).await;
    assert!(matches!(
        reach_listen_or_socket(&relay, None, false).await,
        Ok(Reached::Socket(_))
    ));
    assert!(matches!(
        reach_listen_or_socket(&relay, Some(PIN), false).await,
        Err(Error::NoQuic)
    ));
    let private = info_server(info(true)).await;
    assert!(matches!(
        reach_listen_or_socket(&private, None, false).await,
        Err(Error::ListenTokenRequired)
    ));
}

#[test]
fn a_websocket_stands_in_only_where_it_protects_enough() {
    // Secure, pinned, with a token.
    assert!(socket_will_do(true, false, false));
    assert!(socket_will_do(true, true, false));
    assert!(socket_will_do(true, false, true));
    assert!(!socket_will_do(true, true, true));
    assert!(socket_will_do(false, false, false));
    assert!(!socket_will_do(false, true, false));
    assert!(!socket_will_do(false, false, true));
    assert!(!socket_will_do(false, true, true));
}

#[tokio::test]
async fn an_answer_is_not_mistaken_for_a_network_without_udp() {
    use quinn::ConnectionError::{Reset, TimedOut};
    let reach = |answers: Option<SocketAddr>| async move {
        reach_unless_blocked(&addresses(), |address| async move {
            let error = if answers == Some(address) {
                Reset
            } else {
                TimedOut
            };
            Err::<(), _>(Error::Connection(error))
        })
        .await
        .unwrap_err()
    };
    assert!(blocked(&reach(None).await));
    // Whichever address answered, however many stayed silent.
    for address in addresses() {
        let error = reach(Some(address)).await;
        assert!(matches!(error, Error::Connection(Reset)), "{error:?}");
    }
}
