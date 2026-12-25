//! Which names may carry a secret, and what each way to sign in needs.
use super::{Auth, Error, Result, Server};
use crate::client::{ClientAuth, oauth::validate_callback_url, validate_mcp_url};
use std::collections::BTreeSet;
use url::Url;

const MAX_KEYS: usize = 16;
const MAX_TEXT: usize = 2048;

/// A header name that may carry a secret: an HTTP token that the MCP transport
/// does not set itself. `Authorization` is allowed.
pub fn valid_header(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    (1..=64).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
        && !["content-", "accept", "mcp-", "proxy-"]
            .iter()
            .any(|prefix| lower.starts_with(prefix))
        && !matches!(
            lower.as_str(),
            "host"
                | "connection"
                | "keep-alive"
                | "transfer-encoding"
                | "te"
                | "upgrade"
                | "trailer"
                | "expect"
                | "last-event-id"
                | "user-agent"
        )
}

/// Whether a URL parameter's name says its value is a secret, such as
/// `api_key`, `token` or `sig`. Those belong in `params`, not in the URL.
pub fn secret_param(name: &str) -> bool {
    // Only the last word counts: `project_key` holds a key, `key_id` does not.
    let mut word = String::new();
    let mut joined = String::new();
    let mut previous = ' ';
    for c in name.trim_end_matches(|c: char| !c.is_alphabetic()).chars() {
        if !c.is_alphanumeric() || (c.is_uppercase() && previous.is_lowercase()) {
            word.clear();
        }
        if c.is_alphanumeric() {
            word.extend(c.to_lowercase());
            joined.extend(c.to_lowercase());
        }
        previous = c;
    }
    matches!(
        word.as_str(),
        "key"
            | "auth"
            | "authorization"
            | "bearer"
            | "credential"
            | "credentials"
            | "jwt"
            | "pass"
            | "passwd"
            | "pwd"
            | "sig"
    ) || [
        "apikey",
        "accesskey",
        "authkey",
        "secretkey",
        "token",
        "secret",
        "password",
        "signature",
    ]
    .iter()
    .any(|end| joined.ends_with(end))
}

fn valid_param(name: &str) -> bool {
    (1..=64).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_graphic())
}

/// Space separated scope tokens (RFC 6749, section 3.3).
fn valid_scope(scope: &str) -> bool {
    scope.len() <= MAX_TEXT
        && scope.split(' ').all(|token| {
            !token.is_empty()
                && token
                    .bytes()
                    .all(|b| b.is_ascii_graphic() && b != b'"' && b != b'\\')
        })
}

fn valid_endpoint(url: &str) -> bool {
    url.len() <= MAX_TEXT && validate_mcp_url(url).is_ok()
}

/// Checks the authentication of a server reached at `url`.
pub(super) fn validate(server: &Server, url: &str) -> Result<()> {
    let app = &server.app;
    let keyed = server.secret_headers().next().is_some() || !server.params.is_empty();
    let valid = match server.auth {
        // Older settings may hold a client ID here. It is not used, and must
        // not keep the whole file from loading.
        Auth::Header => keyed && valid_keys(server, url) && app.is_empty(),
        Auth::None | Auth::Bearer => !keyed && app.is_empty(),
        Auth::Oauth => {
            let own = app.client_auth != ClientAuth::None
                || app.authorization_endpoint.is_some()
                || app.token_endpoint.is_some()
                || app.callback_url.is_some();
            !keyed
                && (!own || valid_client(server))
                && app.authorization_endpoint.is_some() == app.token_endpoint.is_some()
        }
        Auth::ClientCredentials => {
            !keyed
                && valid_client(server)
                && app.client_auth != ClientAuth::None
                && app.authorization_endpoint.is_none()
                && app.callback_url.is_none()
        }
    };
    let fields = app.scope.as_deref().is_none_or(valid_scope)
        && [&app.authorization_endpoint, &app.token_endpoint]
            .into_iter()
            .flatten()
            .all(|url| valid_endpoint(url))
        && app
            .callback_url
            .as_deref()
            .is_none_or(|url| url.len() <= MAX_TEXT && validate_callback_url(url).is_ok());
    if valid && fields {
        Ok(())
    } else {
        Err(Error::Invalid)
    }
}

fn valid_client(server: &Server) -> bool {
    server.client_id.as_deref().is_some_and(|id| {
        !id.trim().is_empty() && id.len() <= MAX_TEXT && !id.chars().any(char::is_control)
    })
}

fn valid_keys(server: &Server, url: &str) -> bool {
    let Ok(url) = Url::parse(url.trim()) else {
        return false;
    };
    let mut headers = BTreeSet::new();
    let mut params: BTreeSet<_> = url
        .query_pairs()
        .map(|(name, _)| name.into_owned())
        .collect();
    server.secret_headers().count() + server.params.len() <= MAX_KEYS
        && server
            .secret_headers()
            .all(|name| valid_header(name) && headers.insert(name.to_ascii_lowercase()))
        && server
            .params
            .iter()
            .all(|name| valid_param(name) && params.insert(name.clone()))
}
