//! One browser that reached the web share through the relay: TLS ends
//! here with the share's own certificate, then the same router serves it
//! that serves phones on the network. A name other than the share's,
//! under the same wildcard, is closed after the handshake: the relay only
//! knew the host, so the share's label is checked here.

use super::WebShare;
use crate::relay::Served;
use crate::web::{Peer, Relayed};
use axum::{Extension, extract::ConnectInfo};
use hyper_util::{rt::TokioIo, service::TowerToHyperService};
use sheprd_relay::client::Visitor;
use std::time::Duration;

/// Answers 404 for the routes only the network serves
/// ([`crate::web::NOT_ON_WEB_SHARE`]).
async fn refuse_local_routes(
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    use axum::response::IntoResponse;
    if crate::web::NOT_ON_WEB_SHARE.contains(&request.uri().path()) {
        return axum::http::StatusCode::NOT_FOUND.into_response();
    }
    next.run(request).await
}

/// How long a browser has to finish its TLS handshake.
const HANDSHAKE: Duration = Duration::from_secs(10);

/// Serves `visitor` until it closes. Failures end it alone; the log names
/// no address.
pub(crate) async fn visitor(web: &WebShare, visitor: Visitor, served: Served) {
    let Some(tls) = web.tls() else {
        tracing::debug!("a browser came before the web share had a certificate");
        return;
    };
    let address = visitor.address;
    let io = tokio::io::join(visitor.recv, visitor.send);
    let accepted =
        tokio::time::timeout(HANDSHAKE, tokio_rustls::TlsAcceptor::from(tls).accept(io)).await;
    let Ok(Ok(stream)) = accepted else {
        tracing::debug!("a browser's TLS handshake failed");
        return;
    };
    let asked = stream
        .get_ref()
        .1
        .server_name()
        .map(str::to_ascii_lowercase);
    match web.target(asked.as_deref()) {
        Some(super::Target::Ui) => {}
        Some(super::Target::Hooks) => return hooks(web, address, stream).await,
        None => {
            tracing::debug!("a browser asked for another share under this host");
            return;
        }
    }
    // The browser's own address, as the relay saw it, keys rate limits and
    // logs; the marker says the request came through a relay.
    let service = TowerToHyperService::new(
        served
            .router
            .layer(axum::middleware::from_fn(refuse_local_routes))
            .layer(Extension(ConnectInfo(Peer(address))))
            .layer(Extension(Relayed)),
    );
    let ended = hyper::server::conn::http1::Builder::new()
        .serve_connection(TokioIo::new(stream), service)
        .with_upgrades()
        .await;
    if let Err(error) = ended {
        tracing::debug!(error = %error, "a web share connection ended");
    }
}

/// Serves a webhook sender (`super::hooks`) until it closes, or for
/// [`super::hooks::CONNECTION`] at most.
async fn hooks<S>(web: &WebShare, address: std::net::SocketAddr, stream: S)
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
{
    let service = hyper::service::service_fn(|request| async move {
        Ok::<_, std::convert::Infallible>(super::hooks::handle(web, address, request).await)
    });
    let connection = hyper::server::conn::http1::Builder::new()
        .max_buf_size(64 * 1024)
        .serve_connection(TokioIo::new(stream), service);
    match tokio::time::timeout(super::hooks::CONNECTION, connection).await {
        Ok(Err(error)) => tracing::debug!(error = %error, "a webhook connection ended"),
        Err(_) => tracing::debug!("a webhook connection stayed open too long"),
        Ok(Ok(())) => {}
    }
}
