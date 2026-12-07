//! DigitalOcean OAuth 2.0 public-client flow using Dynamic Client Registration
//! (RFC 7591) + PKCE (S256). Requires no client secret and no manual DigitalOcean
//! application setup; runs a one-shot loopback callback listener on desktop.

use super::error::{Error, Result};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    io::{self, Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

pub const OAUTH_BASE: &str = "https://cloud.digitalocean.com";
pub const OAUTH_SCOPE: &str = "read write";
pub const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(5 * 60);

const ACCEPT_POLL: Duration = Duration::from_millis(50);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);
const REQUEST_LIMIT: usize = 8 * 1024;
const HTTP_TIMEOUT: Duration = Duration::from_secs(20);
const REFRESH_LEEWAY_SECS: u64 = 300;
const CLIENT_NAME: &str = "Sheprd";

/// Persisted DigitalOcean OAuth token set.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OAuthTokens {
    pub client_id: String,
    pub access_token: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh_token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at_unix: Option<u64>,
}

impl OAuthTokens {
    pub fn is_expiring(&self, now_unix: u64) -> bool {
        self.expires_at_unix
            .is_some_and(|exp| now_unix.saturating_add(REFRESH_LEEWAY_SECS) >= exp)
    }
}

/// DigitalOcean OAuth client (configurable base URL for tests).
#[derive(Clone, Debug)]
pub struct OAuthClient {
    base_url: String,
    agent: ureq::Agent,
}

impl Default for OAuthClient {
    fn default() -> Self {
        Self::new(OAUTH_BASE)
    }
}

impl OAuthClient {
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

    /// Registers a public PKCE OAuth client for `redirect_uri` via RFC 7591.
    pub fn register_public_client(&self, redirect_uri: &str) -> Result<String> {
        let url = format!("{}/v1/oauth/register", self.base_url);
        let payload = serde_json::json!({
            "client_name": CLIENT_NAME,
            "redirect_uris": [redirect_uri],
            "grant_types": ["authorization_code", "refresh_token"],
            "response_types": ["code"],
            "token_endpoint_auth_method": "none",
        });
        let bytes = serde_json::to_vec(&payload).map_err(|e| Error::Format(e.to_string()))?;
        let mut resp = self
            .agent
            .post(&url)
            .header("Content-Type", "application/json")
            .header("Accept", "application/json")
            .header("User-Agent", "Sheprd/1")
            .send(&bytes[..])
            .map_err(|e| Error::Network(e.to_string()))?;
        let status = resp.status().as_u16();
        let body = resp
            .body_mut()
            .read_to_string()
            .map_err(|e| Error::Network(e.to_string()))?;
        if !(200..300).contains(&status) {
            return Err(Error::OAuth(extract_oauth_error(&body, status)));
        }
        #[derive(Deserialize)]
        struct RegisterResponse {
            client_id: String,
        }
        let parsed: RegisterResponse =
            serde_json::from_str(&body).map_err(|e| Error::Format(e.to_string()))?;
        if parsed.client_id.trim().is_empty() {
            return Err(Error::Format("OAuth registration omitted client_id".into()));
        }
        Ok(parsed.client_id)
    }

    /// Starts a desktop loopback PKCE sign-in: binds `127.0.0.1:0`, registers a
    /// public DigitalOcean client, and returns the authorize URL + listener.
    pub fn begin_loopback(&self) -> Result<PendingSignIn> {
        let addr = SocketAddr::from(([127, 0, 0, 1], 0));
        let listener = TcpListener::bind(addr)
            .map_err(|e| Error::OAuth(format!("Could not listen on localhost: {e}")))?;
        listener
            .set_nonblocking(true)
            .map_err(|e| Error::OAuth(format!("Could not configure localhost listener: {e}")))?;
        let port = listener
            .local_addr()
            .map_err(|e| Error::OAuth(e.to_string()))?
            .port();
        let redirect_uri = format!("http://127.0.0.1:{port}/callback");
        let client_id = self.register_public_client(&redirect_uri)?;
        let state = random_url_safe(16)?;
        let verifier = random_url_safe(32)?;
        let challenge = pkce_challenge(&verifier);
        let url = build_authorize_url(
            &self.base_url,
            &client_id,
            &redirect_uri,
            &state,
            &challenge,
        )?;
        Ok(PendingSignIn {
            url,
            client_id,
            redirect_uri,
            state,
            verifier,
            listener,
            oauth: self.clone(),
        })
    }

    /// Exchanges an authorization code + PKCE verifier for access/refresh tokens.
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

    /// Refreshes an expired access token using the stored refresh token.
    pub fn refresh(&self, client_id: &str, refresh_token: &str) -> Result<OAuthTokens> {
        let form = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("grant_type", "refresh_token")
            .append_pair("client_id", client_id)
            .append_pair("refresh_token", refresh_token)
            .finish();
        self.post_token_form(client_id, &form)
    }

    /// Best-effort token revocation on sign-out.
    pub fn revoke(&self, token: &str) -> Result<()> {
        let url = format!("{}/v1/oauth/revoke", self.base_url);
        let form = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("token", token)
            .finish();
        let _ = self
            .agent
            .post(&url)
            .header("Content-Type", "application/x-www-form-urlencoded")
            .header("Authorization", &format!("Bearer {token}"))
            .header("User-Agent", "Sheprd/1")
            .send(form.as_bytes());
        Ok(())
    }

    fn post_token_form(&self, client_id: &str, form: &str) -> Result<OAuthTokens> {
        let url = format!("{}/v1/oauth/token", self.base_url);
        let mut resp = self
            .agent
            .post(&url)
            .header("Content-Type", "application/x-www-form-urlencoded")
            .header("Accept", "application/json")
            .header("User-Agent", "Sheprd/1")
            .send(form.as_bytes())
            .map_err(|e| Error::Network(e.to_string()))?;
        let status = resp.status().as_u16();
        let body = resp
            .body_mut()
            .read_to_string()
            .map_err(|e| Error::Network(e.to_string()))?;
        if !(200..300).contains(&status) {
            return Err(Error::OAuth(extract_oauth_error(&body, status)));
        }
        #[derive(Deserialize)]
        struct TokenResponse {
            access_token: String,
            #[serde(default)]
            refresh_token: Option<String>,
            #[serde(default)]
            expires_in: Option<u64>,
        }
        let parsed: TokenResponse =
            serde_json::from_str(&body).map_err(|e| Error::Format(e.to_string()))?;
        if parsed.access_token.trim().is_empty() {
            return Err(Error::Format(
                "OAuth token response omitted access_token".into(),
            ));
        }
        let expires_at_unix = parsed
            .expires_in
            .map(|secs| unix_now().saturating_add(secs));
        Ok(OAuthTokens {
            client_id: client_id.to_owned(),
            access_token: parsed.access_token,
            refresh_token: parsed.refresh_token.filter(|s| !s.trim().is_empty()),
            expires_at_unix,
        })
    }
}

/// An in-flight desktop OAuth loopback sign-in waiting for the browser callback.
pub struct PendingSignIn {
    pub url: String,
    pub client_id: String,
    pub redirect_uri: String,
    state: String,
    verifier: String,
    listener: TcpListener,
    oauth: OAuthClient,
}

impl PendingSignIn {
    /// Blocks on a background thread until DigitalOcean redirects to localhost,
    /// exchanges the code for tokens, and replies with a clean confirmation page.
    pub fn finish(self, cancelled: impl Fn() -> bool) -> Result<OAuthTokens> {
        let deadline = Instant::now() + SIGN_IN_TIMEOUT;
        let (mut stream, code_result) = self.wait_for_callback(&cancelled, deadline)?;
        let result = code_result.and_then(|code| {
            if cancelled() {
                return Err(Error::Cancelled);
            }
            let tokens = self.oauth.exchange_code(
                &self.client_id,
                &code,
                &self.redirect_uri,
                &self.verifier,
            )?;
            if cancelled() {
                return Err(Error::Cancelled);
            }
            Ok(tokens)
        });
        let (status, title, body) = match &result {
            Ok(_) => (
                "200 OK",
                "Signed in to DigitalOcean",
                "You can close this tab and return to Sheprd.",
            ),
            Err(Error::Cancelled) => (
                "200 OK",
                "Sign-in cancelled",
                "You can close this tab and return to Sheprd.",
            ),
            Err(err) => (
                "400 Bad Request",
                "DigitalOcean sign-in failed",
                &format!("Return to Sheprd and try again. ({err})")[..],
            ),
        };
        let html = format!(
            "<!doctype html><html><head><meta charset='utf-8'><title>{title}</title>\
             <style>body{{font-family:-apple-system,system-ui,sans-serif;max-width:460px;\
             margin:80px auto;padding:0 24px;color:#111;}}h1{{font-size:20px;}}</style>\
             </head><body><h1>{title}</h1><p>{body}</p></body></html>"
        );
        let reply = format!(
            "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{html}",
            html.len()
        );
        let _ = stream.write_all(reply.as_bytes());
        let _ = stream.flush();
        result
    }

    fn wait_for_callback(
        &self,
        cancelled: &impl Fn() -> bool,
        deadline: Instant,
    ) -> Result<(TcpStream, Result<String>)> {
        loop {
            if cancelled() {
                return Err(Error::Cancelled);
            }
            if Instant::now() >= deadline {
                return Err(Error::OAuth(
                    "Timed out waiting for DigitalOcean sign-in.".into(),
                ));
            }
            match self.listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(REQUEST_TIMEOUT));
                    let _ = stream.set_write_timeout(Some(REQUEST_TIMEOUT));
                    let Some(target) = read_request_target(&mut stream) else {
                        continue;
                    };
                    if !target.starts_with("/callback") {
                        let _ = stream.write_all(
                            b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                        );
                        continue;
                    }
                    let parsed = parse_callback_target(&target, &self.state);
                    return Ok((stream, parsed));
                }
                Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                    std::thread::sleep(ACCEPT_POLL);
                }
                Err(err) => {
                    return Err(Error::OAuth(format!("Callback listener failed: {err}")));
                }
            }
        }
    }
}

pub fn pkce_challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

pub fn build_authorize_url(
    base_url: &str,
    client_id: &str,
    redirect_uri: &str,
    state: &str,
    challenge: &str,
) -> Result<String> {
    let base = format!("{}/v1/oauth/authorize", base_url.trim_end_matches('/'));
    let mut url = url::Url::parse(&base).map_err(|e| Error::Format(e.to_string()))?;
    url.query_pairs_mut()
        .append_pair("response_type", "code")
        .append_pair("client_id", client_id)
        .append_pair("redirect_uri", redirect_uri)
        .append_pair("scope", OAUTH_SCOPE)
        .append_pair("state", state)
        .append_pair("code_challenge", challenge)
        .append_pair("code_challenge_method", "S256");
    Ok(url.into())
}

pub fn parse_callback_target(target: &str, expected_state: &str) -> Result<String> {
    let full = format!("http://127.0.0.1{target}");
    let url = url::Url::parse(&full).map_err(|e| Error::OAuth(e.to_string()))?;
    let mut code = None;
    let mut state = None;
    let mut err = None;
    let mut err_desc = None;
    for (k, v) in url.query_pairs() {
        match k.as_ref() {
            "code" => code = Some(v.into_owned()),
            "state" => state = Some(v.into_owned()),
            "error" => err = Some(v.into_owned()),
            "error_description" => err_desc = Some(v.into_owned()),
            _ => {}
        }
    }
    if state.as_deref() != Some(expected_state) {
        return Err(Error::OAuth(
            "DigitalOcean sign-in state mismatch. Please try again.".into(),
        ));
    }
    if let Some(error) = err {
        let detail = err_desc.unwrap_or(error);
        return Err(Error::OAuth(detail));
    }
    code.filter(|c| !c.is_empty())
        .ok_or_else(|| Error::OAuth("DigitalOcean did not return an authorization code.".into()))
}

fn read_request_target(stream: &mut TcpStream) -> Option<String> {
    let mut buf = [0u8; REQUEST_LIMIT];
    let mut total = 0;
    while total < buf.len() {
        match stream.read(&mut buf[total..]) {
            Ok(0) => break,
            Ok(n) => {
                total += n;
                if buf[..total].windows(4).any(|w| w == b"\r\n\r\n") {
                    break;
                }
            }
            Err(_) => break,
        }
    }
    let text = std::str::from_utf8(&buf[..total]).ok()?;
    let first_line = text.lines().next()?;
    let mut parts = first_line.split_whitespace();
    let method = parts.next()?;
    if method != "GET" {
        return None;
    }
    parts.next().map(ToOwned::to_owned)
}

fn random_url_safe(bytes: usize) -> Result<String> {
    let mut buf = vec![0u8; bytes];
    getrandom::fill(&mut buf).map_err(Error::Entropy)?;
    Ok(URL_SAFE_NO_PAD.encode(&buf))
}

fn extract_oauth_error(body: &str, status: u16) -> String {
    #[derive(Deserialize)]
    struct ErrBody {
        #[serde(default)]
        error_description: Option<String>,
        #[serde(default)]
        error: Option<String>,
        #[serde(default)]
        message: Option<String>,
    }
    if let Ok(parsed) = serde_json::from_str::<ErrBody>(body)
        && let Some(msg) = parsed
            .error_description
            .or(parsed.message)
            .or(parsed.error)
            .filter(|s| !s.trim().is_empty())
    {
        return msg;
    }
    format!("HTTP {status}")
}

pub fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}
