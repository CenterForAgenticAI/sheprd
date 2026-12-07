//! Multi-provider OAuth 2.0 sign-in for cloud server deploys:
//! - DigitalOcean: PKCE + RFC 7591 Dynamic Client Registration (zero setup).
//! - Linode / Akamai: Public client implicit grant (`response_type=token`)
//!   against `https://login.linode.com/oauth/authorize`.
//! - Vultr: Authorization Code + PKCE (S256) against
//!   `https://login.vultr.com/oauth/{authorize,token}` with refresh tokens.
//! - Hetzner Cloud: No OAuth 2.0 API (project-scoped static API tokens only).

use super::{
    credentials::StoredAuth,
    error::{Error, Result},
    oauth::{
        OAuthClient, OAuthTokens, SIGN_IN_TIMEOUT, extract_oauth_error, parse_callback_target,
        pkce_challenge, random_url_safe, unix_now,
    },
    sizes::ServerProvider,
};
use serde::Deserialize;
use std::{
    io::{self, Read, Write},
    net::{TcpListener, TcpStream},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

/// Optional built-in Linode public OAuth app client ID (can also be supplied at
/// runtime via `SHEPRD_LINODE_OAUTH_CLIENT_ID`).
pub const LINODE_OAUTH_CLIENT_ID: &str = "";
/// Optional built-in Vultr public PKCE OAuth app client ID (can also be
/// supplied at runtime via `SHEPRD_VULTR_OAUTH_CLIENT_ID`).
pub const VULTR_OAUTH_CLIENT_ID: &str = "";

pub const LINODE_OAUTH_BASE: &str = "https://login.linode.com";
pub const LINODE_OAUTH_SCOPE: &str = "linodes:read_write account:read_only";
pub const LINODE_DESKTOP_PORT: u16 = 48921;
pub const LINODE_DESKTOP_REDIRECT_URI: &str = "http://127.0.0.1:48921/oauth/linode";
pub const LINODE_MOBILE_REDIRECT_URI: &str = "herdr-remote://oauth/linode";

pub const VULTR_OAUTH_BASE: &str = "https://login.vultr.com";
pub const VULTR_OAUTH_SCOPE: &str = "openid offline_access";
pub const VULTR_DESKTOP_PORT: u16 = 48922;
pub const VULTR_DESKTOP_REDIRECT_URI: &str = "http://127.0.0.1:48922/oauth/vultr";
pub const VULTR_MOBILE_REDIRECT_URI: &str = "herdr-remote://oauth/vultr";

const ACCEPT_POLL: Duration = Duration::from_millis(50);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);
const REQUEST_LIMIT: usize = 16 * 1024;
const HTTP_TIMEOUT: Duration = Duration::from_secs(20);

/// Describes whether one-click OAuth sign-in is ready for a provider.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OAuthAvailability {
    /// Ready to launch browser OAuth immediately.
    Ready,
    /// Provider supports OAuth, but no registered `client_id` is configured yet.
    NeedsClientId {
        apps_url: &'static str,
        env_var: &'static str,
        desktop_redirect_uri: &'static str,
        mobile_redirect_uri: &'static str,
    },
    /// Provider does not expose an OAuth 2.0 API (API token only).
    Unsupported,
}

/// Resolves the configured OAuth `client_id` for `provider` (checking runtime
/// environment override first, then compile-time constant).
pub fn oauth_client_id(provider: ServerProvider) -> Option<String> {
    let (env_key, builtin) = match provider {
        ServerProvider::Linode => ("SHEPRD_LINODE_OAUTH_CLIENT_ID", LINODE_OAUTH_CLIENT_ID),
        ServerProvider::Vultr => ("SHEPRD_VULTR_OAUTH_CLIENT_ID", VULTR_OAUTH_CLIENT_ID),
        ServerProvider::DigitalOcean | ServerProvider::Hetzner => return None,
    };
    if let Ok(val) = std::env::var(env_key) {
        let trimmed = val.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_owned());
        }
    }
    let trimmed = builtin.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_owned())
    }
}

/// Reports whether one-click OAuth is ready, needs an OAuth app `client_id`,
/// or is unsupported by the provider.
pub fn oauth_availability(provider: ServerProvider) -> OAuthAvailability {
    match provider {
        ServerProvider::DigitalOcean => OAuthAvailability::Ready,
        ServerProvider::Hetzner => OAuthAvailability::Unsupported,
        ServerProvider::Linode => {
            if oauth_client_id(provider).is_some() {
                OAuthAvailability::Ready
            } else {
                OAuthAvailability::NeedsClientId {
                    apps_url: "https://cloud.linode.com/profile/clients",
                    env_var: "SHEPRD_LINODE_OAUTH_CLIENT_ID",
                    desktop_redirect_uri: LINODE_DESKTOP_REDIRECT_URI,
                    mobile_redirect_uri: LINODE_MOBILE_REDIRECT_URI,
                }
            }
        }
        ServerProvider::Vultr => {
            if oauth_client_id(provider).is_some() {
                OAuthAvailability::Ready
            } else {
                OAuthAvailability::NeedsClientId {
                    apps_url: "https://my.vultr.com/settings/#settingsapi",
                    env_var: "SHEPRD_VULTR_OAUTH_CLIENT_ID",
                    desktop_redirect_uri: VULTR_DESKTOP_REDIRECT_URI,
                    mobile_redirect_uri: VULTR_MOBILE_REDIRECT_URI,
                }
            }
        }
    }
}

/// Builds a Linode public-client implicit OAuth authorization URL.
pub fn build_linode_authorize_url(
    base_url: &str,
    client_id: &str,
    redirect_uri: &str,
    state: &str,
) -> Result<String> {
    let base = format!("{}/oauth/authorize", base_url.trim_end_matches('/'));
    let mut url = url::Url::parse(&base).map_err(|e| Error::Format(e.to_string()))?;
    url.query_pairs_mut()
        .append_pair("response_type", "token")
        .append_pair("client_id", client_id)
        .append_pair("redirect_uri", redirect_uri)
        .append_pair("scopes", LINODE_OAUTH_SCOPE)
        .append_pair("state", state);
    Ok(url.into())
}

/// Parses the fragment string (`access_token=...&expires_in=...&state=...`)
/// returned by Linode's public OAuth callback.
pub fn parse_linode_fragment(
    fragment: &str,
    client_id: &str,
    expected_state: &str,
) -> Result<OAuthTokens> {
    let trimmed = fragment.trim().trim_start_matches('#');
    let mut access_token = None;
    let mut expires_in: Option<u64> = None;
    let mut state = None;
    let mut err = None;
    let mut err_desc = None;
    for (k, v) in url::form_urlencoded::parse(trimmed.as_bytes()) {
        match k.as_ref() {
            "access_token" => access_token = Some(v.into_owned()),
            "expires_in" => expires_in = v.parse().ok(),
            "state" => state = Some(v.into_owned()),
            "error" => err = Some(v.into_owned()),
            "error_description" => err_desc = Some(v.into_owned()),
            _ => {}
        }
    }
    if state.as_deref() != Some(expected_state) {
        return Err(Error::OAuth(
            "Linode sign-in state mismatch. Please try again.".into(),
        ));
    }
    if let Some(error) = err {
        return Err(Error::OAuth(err_desc.unwrap_or(error)));
    }
    let token = access_token
        .filter(|t| !t.is_empty())
        .ok_or_else(|| Error::OAuth("Linode did not return an access token.".into()))?;
    let expires_at_unix = expires_in.map(|secs| unix_now().saturating_add(secs));
    Ok(OAuthTokens {
        client_id: client_id.to_owned(),
        access_token: token,
        refresh_token: None,
        expires_at_unix,
    })
}

/// Builds a Vultr Authorization Code + PKCE (S256) authorization URL.
pub fn build_vultr_authorize_url(
    base_url: &str,
    client_id: &str,
    redirect_uri: &str,
    state: &str,
    challenge: &str,
) -> Result<String> {
    let base = format!("{}/oauth/authorize", base_url.trim_end_matches('/'));
    let mut url = url::Url::parse(&base).map_err(|e| Error::Format(e.to_string()))?;
    url.query_pairs_mut()
        .append_pair("response_type", "code")
        .append_pair("client_id", client_id)
        .append_pair("redirect_uri", redirect_uri)
        .append_pair("scope", VULTR_OAUTH_SCOPE)
        .append_pair("state", state)
        .append_pair("code_challenge", challenge)
        .append_pair("code_challenge_method", "S256");
    Ok(url.into())
}

/// Vultr OAuth 2.0 PKCE client (configurable base URL for tests).
#[derive(Clone, Debug)]
pub struct VultrOAuthClient {
    base_url: String,
    agent: ureq::Agent,
}

impl Default for VultrOAuthClient {
    fn default() -> Self {
        Self::new(VULTR_OAUTH_BASE)
    }
}

impl VultrOAuthClient {
    pub fn new(base_url: impl Into<String>) -> Self {
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(HTTP_TIMEOUT))
            .http_status_as_error(false)
            .build();
        Self {
            base_url: base_url.into().trim_end_matches('/').to_owned(),
            agent: ureq::Agent::new_with_config(config),
        }
    }

    pub fn exchange_code(
        &self,
        client_id: &str,
        code: &str,
        redirect_uri: &str,
        code_verifier: &str,
    ) -> Result<OAuthTokens> {
        let form = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("grant_type", "authorization_code")
            .append_pair("client_id", client_id)
            .append_pair("code", code)
            .append_pair("redirect_uri", redirect_uri)
            .append_pair("code_verifier", code_verifier)
            .finish();
        self.post_token_form(client_id, &form)
    }

    pub fn refresh(&self, client_id: &str, refresh_token: &str) -> Result<OAuthTokens> {
        let form = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("grant_type", "refresh_token")
            .append_pair("client_id", client_id)
            .append_pair("refresh_token", refresh_token)
            .finish();
        self.post_token_form(client_id, &form)
    }

    fn post_token_form(&self, client_id: &str, form_body: &str) -> Result<OAuthTokens> {
        let url = format!("{}/oauth/token", self.base_url);
        let mut resp = self
            .agent
            .post(&url)
            .header("Content-Type", "application/x-www-form-urlencoded")
            .header("Accept", "application/json")
            .send(form_body.as_bytes())
            .map_err(|e| Error::Network(e.to_string()))?;
        let status = resp.status().as_u16();
        let body = resp.body_mut().read_to_string().unwrap_or_default();
        if !(200..300).contains(&status) {
            return Err(Error::OAuth(extract_oauth_error(&body, status)));
        }
        #[derive(Deserialize)]
        struct TokenResp {
            access_token: String,
            #[serde(default)]
            refresh_token: Option<String>,
            #[serde(default)]
            expires_in: Option<u64>,
        }
        let parsed: TokenResp =
            serde_json::from_str(&body).map_err(|e| Error::Format(e.to_string()))?;
        if parsed.access_token.trim().is_empty() {
            return Err(Error::OAuth("Vultr returned an empty access token.".into()));
        }
        let expires_at_unix = parsed
            .expires_in
            .map(|secs| unix_now().saturating_add(secs));
        Ok(OAuthTokens {
            client_id: client_id.to_owned(),
            access_token: parsed.access_token,
            refresh_token: parsed.refresh_token,
            expires_at_unix,
        })
    }
}

/// Runs desktop OAuth sign-in for `provider`, opening the system browser via
/// `open_url` and listening on the provider's loopback callback. Blocking.
pub fn sign_in_provider(
    provider: ServerProvider,
    cancelled: &AtomicBool,
    open_url: impl FnOnce(&str) -> Result<()>,
) -> Result<StoredAuth> {
    match provider {
        ServerProvider::DigitalOcean => {
            let oauth = OAuthClient::default();
            let pending = oauth.begin_loopback()?;
            open_url(&pending.url)?;
            let tokens = pending.finish(|| cancelled.load(Ordering::Acquire))?;
            Ok(StoredAuth::OAuth(tokens))
        }
        ServerProvider::Hetzner => Err(Error::OAuth(
            "Hetzner Cloud does not support OAuth; use a project API token.".into(),
        )),
        ServerProvider::Linode => sign_in_linode(cancelled, open_url).map(StoredAuth::OAuth),
        ServerProvider::Vultr => sign_in_vultr(cancelled, open_url).map(StoredAuth::OAuth),
    }
}

/// Refreshes an expiring OAuth token set for `provider` when supported.
pub fn refresh_provider_oauth(
    provider: ServerProvider,
    tokens: &OAuthTokens,
) -> Result<OAuthTokens> {
    let Some(refresh) = tokens.refresh_token.as_deref() else {
        return Err(Error::Auth);
    };
    match provider {
        ServerProvider::DigitalOcean => OAuthClient::default().refresh(&tokens.client_id, refresh),
        ServerProvider::Vultr => VultrOAuthClient::default().refresh(&tokens.client_id, refresh),
        ServerProvider::Linode | ServerProvider::Hetzner => Err(Error::Auth),
    }
}

/// Best-effort revocation on sign-out.
pub fn revoke_provider_oauth(provider: ServerProvider, access_token: &str) {
    if provider == ServerProvider::DigitalOcean {
        let _ = OAuthClient::default().revoke(access_token);
    }
}

fn sign_in_linode(
    cancelled: &AtomicBool,
    open_url: impl FnOnce(&str) -> Result<()>,
) -> Result<OAuthTokens> {
    let client_id = oauth_client_id(ServerProvider::Linode).ok_or_else(|| {
        Error::OAuth(
            "Linode OAuth client ID is not configured (set SHEPRD_LINODE_OAUTH_CLIENT_ID or register at cloud.linode.com/profile/clients)."
                .into(),
        )
    })?;
    let listener = TcpListener::bind(("127.0.0.1", LINODE_DESKTOP_PORT)).map_err(|e| {
        Error::OAuth(format!(
            "Could not bind Linode OAuth callback port {LINODE_DESKTOP_PORT}: {e}"
        ))
    })?;
    listener
        .set_nonblocking(true)
        .map_err(|e| Error::OAuth(e.to_string()))?;

    let state = random_url_safe(24)?;
    let url = build_linode_authorize_url(
        LINODE_OAUTH_BASE,
        &client_id,
        LINODE_DESKTOP_REDIRECT_URI,
        &state,
    )?;
    open_url(&url)?;

    let fragment = wait_for_fragment_callback(&listener, "/oauth/linode", cancelled)?;
    parse_linode_fragment(&fragment, &client_id, &state)
}

fn sign_in_vultr(
    cancelled: &AtomicBool,
    open_url: impl FnOnce(&str) -> Result<()>,
) -> Result<OAuthTokens> {
    let client_id = oauth_client_id(ServerProvider::Vultr).ok_or_else(|| {
        Error::OAuth(
            "Vultr OAuth client ID is not configured (set SHEPRD_VULTR_OAUTH_CLIENT_ID or register an OAuth app in Vultr settings)."
                .into(),
        )
    })?;
    let listener = TcpListener::bind(("127.0.0.1", VULTR_DESKTOP_PORT)).map_err(|e| {
        Error::OAuth(format!(
            "Could not bind Vultr OAuth callback port {VULTR_DESKTOP_PORT}: {e}"
        ))
    })?;
    listener
        .set_nonblocking(true)
        .map_err(|e| Error::OAuth(e.to_string()))?;

    let verifier = random_url_safe(48)?;
    let challenge = pkce_challenge(&verifier);
    let state = random_url_safe(24)?;
    let url = build_vultr_authorize_url(
        VULTR_OAUTH_BASE,
        &client_id,
        VULTR_DESKTOP_REDIRECT_URI,
        &state,
        &challenge,
    )?;
    open_url(&url)?;

    let target = wait_for_code_callback(&listener, "/oauth/vultr", cancelled)?;
    let code = parse_callback_target(&target, &state)?;
    VultrOAuthClient::default().exchange_code(
        &client_id,
        &code,
        VULTR_DESKTOP_REDIRECT_URI,
        &verifier,
    )
}

fn wait_for_code_callback(
    listener: &TcpListener,
    expected_path: &str,
    cancelled: &AtomicBool,
) -> Result<String> {
    let deadline = Instant::now() + SIGN_IN_TIMEOUT;
    loop {
        if cancelled.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        if Instant::now() >= deadline {
            return Err(Error::OAuth(
                "Sign-in timed out before the browser returned.".into(),
            ));
        }
        match listener.accept() {
            Ok((mut stream, _)) => {
                let _ = stream.set_nonblocking(false);
                let _ = stream.set_read_timeout(Some(REQUEST_TIMEOUT));
                let _ = stream.set_write_timeout(Some(REQUEST_TIMEOUT));
                if let Some((method, target, _)) = read_http_request(&mut stream)
                    && method == "GET"
                    && target.starts_with(expected_path)
                {
                    write_html_response(
                        &mut stream,
                        "200 OK",
                        "<h2>Signed in to Sheprd</h2><p>You can close this tab and return to Sheprd.</p>",
                    );
                    return Ok(target);
                }
                write_html_response(&mut stream, "404 Not Found", "Not found");
            }
            Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                std::thread::sleep(ACCEPT_POLL);
            }
            Err(err) => return Err(Error::OAuth(format!("Callback listener failed: {err}"))),
        }
    }
}

/// Serves a tiny local bridge page on `GET {expected_path}` that forwards the
/// URL `#fragment` to `POST {expected_path}/complete` on the same loopback
/// listener (required for implicit-grant callbacks where browsers do not send
/// `#...` to HTTP servers).
fn wait_for_fragment_callback(
    listener: &TcpListener,
    expected_path: &str,
    cancelled: &AtomicBool,
) -> Result<String> {
    let complete_path = format!("{expected_path}/complete");
    let bridge_html = format!(
        "<!doctype html><html><body style='font-family:system-ui;padding:2rem'>\
         <h2 id='m'>Completing Linode sign-in…</h2>\
         <script>fetch('{complete_path}',{{method:'POST',body:location.hash.slice(1)}})\
         .then(()=>{{document.getElementById('m').textContent='Signed in to Linode — you can close this tab.';}})\
         .catch(()=>{{document.getElementById('m').textContent='Could not send callback to Sheprd.';}});</script>\
         </body></html>"
    );
    let deadline = Instant::now() + SIGN_IN_TIMEOUT;
    loop {
        if cancelled.load(Ordering::Acquire) {
            return Err(Error::Cancelled);
        }
        if Instant::now() >= deadline {
            return Err(Error::OAuth(
                "Sign-in timed out before the browser returned.".into(),
            ));
        }
        match listener.accept() {
            Ok((mut stream, _)) => {
                let _ = stream.set_nonblocking(false);
                let _ = stream.set_read_timeout(Some(REQUEST_TIMEOUT));
                let _ = stream.set_write_timeout(Some(REQUEST_TIMEOUT));
                if let Some((method, target, body)) = read_http_request(&mut stream) {
                    if method == "GET" && target.starts_with(expected_path) {
                        write_html_response(&mut stream, "200 OK", &bridge_html);
                        continue;
                    }
                    if method == "POST" && target.starts_with(&complete_path) {
                        write_html_response(&mut stream, "200 OK", "ok");
                        return Ok(body);
                    }
                }
                write_html_response(&mut stream, "404 Not Found", "Not found");
            }
            Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                std::thread::sleep(ACCEPT_POLL);
            }
            Err(err) => return Err(Error::OAuth(format!("Callback listener failed: {err}"))),
        }
    }
}

fn read_http_request(stream: &mut TcpStream) -> Option<(String, String, String)> {
    let mut buf = vec![0u8; REQUEST_LIMIT];
    let mut total = 0;
    let mut header_end = None;
    let mut content_len = 0usize;
    while total < buf.len() {
        match stream.read(&mut buf[total..]) {
            Ok(0) => break,
            Ok(n) => {
                total += n;
                if header_end.is_none()
                    && let Some(pos) = buf[..total].windows(4).position(|w| w == b"\r\n\r\n")
                {
                    header_end = Some(pos + 4);
                    if let Ok(head) = std::str::from_utf8(&buf[..pos]) {
                        for line in head.lines().skip(1) {
                            if let Some((k, v)) = line.split_once(':')
                                && k.trim().eq_ignore_ascii_case("content-length")
                            {
                                content_len = v.trim().parse().unwrap_or(0);
                            }
                        }
                    }
                }
                if let Some(end) = header_end
                    && total >= end.saturating_add(content_len)
                {
                    break;
                }
            }
            Err(_) => break,
        }
    }
    let end = header_end?;
    let head = std::str::from_utf8(&buf[..end]).ok()?;
    let first = head.lines().next()?;
    let mut parts = first.split_whitespace();
    let method = parts.next()?.to_owned();
    let target = parts.next()?.to_owned();
    let body_end = total.min(end.saturating_add(content_len));
    let body = String::from_utf8_lossy(&buf[end..body_end]).into_owned();
    Some((method, target, body))
}

fn write_html_response(stream: &mut TcpStream, status: &str, body: &str) {
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();
}
