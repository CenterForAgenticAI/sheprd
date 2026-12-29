//! Client identity, and every request to a token or registration endpoint.
use super::{ClientAuth, Error, OAuthMetadata, Result, agent, encode, page::plain};
use crate::client::{Client, SavedCredential, challenge::scopes, http::read_bounded};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use chrono::{Duration, Utc};
use secrecy::{ExposeSecret, SecretString};
use serde::Deserialize;
use serde_json::{Value, json};
use ureq::http::HeaderValue;
use zeroize::Zeroizing;

/// An OAuth client, and how it proves itself to a token endpoint.
#[derive(Clone)]
pub(super) struct Identity {
    pub id: String,
    pub auth: ClientAuth,
    pub secret: Option<SecretString>,
}

impl Identity {
    pub(super) fn public(id: &str) -> Self {
        Self {
            id: id.to_owned(),
            auth: ClientAuth::None,
            secret: None,
        }
    }

    pub(super) fn new(id: &str, auth: ClientAuth, secret: Option<SecretString>) -> Result<Self> {
        let secret = secret.filter(|s| !s.expose_secret().is_empty());
        if auth == ClientAuth::None {
            return Ok(Self::public(id));
        }
        if secret.is_none() {
            return Err(Error::OAuth("enter the client secret of your app".into()));
        }
        Ok(Self {
            id: id.to_owned(),
            auth,
            secret,
        })
    }
}

/// Where tokens come from, and for which MCP server.
pub(super) struct Endpoint<'a> {
    /// Decides which addresses may be reached at all.
    pub resource: Option<&'a str>,
    pub custom_server: bool,
    pub url: &'a str,
}

impl Endpoint<'_> {
    pub(super) fn request(
        &self,
        client: &Identity,
        grant: &[(&str, &str)],
    ) -> Result<ureq::http::Response<ureq::Body>> {
        let mut form = Zeroizing::new(String::new());
        let mut field = |name: &str, value: &str| {
            if !form.is_empty() {
                form.push('&');
            }
            form.push_str(name);
            form.push('=');
            form.push_str(&Zeroizing::new(encode(value)));
        };
        for (name, value) in grant {
            field(name, value);
        }
        let mut request = agent(self.resource, self.custom_server)?
            .post(self.url)
            .header("Content-Type", "application/x-www-form-urlencoded")
            .header("Accept", "application/json");
        match (client.auth, &client.secret) {
            (ClientAuth::None, _) => field("client_id", &client.id),
            (ClientAuth::Post, Some(secret)) => {
                field("client_id", &client.id);
                field("client_secret", secret.expose_secret());
            }
            (ClientAuth::Basic, Some(secret)) => {
                // RFC 6749 section 2.3.1: each half is form encoded first.
                let pair = Zeroizing::new(format!(
                    "{}:{}",
                    *form_encode(&client.id),
                    *form_encode(secret.expose_secret())
                ));
                let value = Zeroizing::new(format!("Basic {}", STANDARD.encode(pair.as_bytes())));
                let mut value = HeaderValue::from_str(&value).map_err(|_| Error::Authentication)?;
                value.set_sensitive(true);
                request = request.header("Authorization", value);
            }
            (ClientAuth::Basic | ClientAuth::Post, None) => return Err(Error::Authentication),
        }
        Ok(request.send(form.as_bytes())?)
    }
}

fn form_encode(raw: &str) -> Zeroizing<String> {
    Zeroizing::new(url::form_urlencoded::byte_serialize(raw.as_bytes()).collect())
}

#[derive(Deserialize)]
pub(super) struct Reply {
    access_token: Option<SecretString>,
    #[serde(default)]
    refresh_token: Option<SecretString>,
    /// Seconds, which some servers send as text.
    #[serde(default)]
    expires_in: Value,
    #[serde(default)]
    scope: Option<String>,
    #[serde(default)]
    error: Option<String>,
}

impl Reply {
    /// Reads a success. Some servers report an error with HTTP 200.
    pub(super) fn read(response: ureq::http::Response<ureq::Body>) -> Result<Self> {
        let reply: Self = serde_json::from_slice(&read_bounded(response)?)?;
        if reply.access_token.is_none() {
            return Err(Error::OAuth(match &reply.error {
                Some(error) => format!("the server gave no token: {}", plain(error)),
                None => "the server gave no token".into(),
            }));
        }
        Ok(reply)
    }

    /// The credential to save. `asked` is what was requested, which is what a
    /// server that names no scope granted (RFC 6749 section 5.1).
    pub(super) fn credential(
        self,
        client: &Identity,
        token_endpoint: &str,
        asked: Option<String>,
    ) -> Result<SavedCredential> {
        let seconds = self
            .expires_in
            .as_f64()
            .or_else(|| self.expires_in.as_str()?.trim().parse().ok())
            .filter(|seconds| *seconds >= 0.0)
            .map(|seconds| seconds.min(86_400.0 * 365.0) as i64);
        Ok(SavedCredential::OAuth {
            access_token: self.access_token.ok_or(Error::Authentication)?,
            refresh_token: self.refresh_token,
            expires_at: seconds.map(|seconds| Utc::now() + Duration::seconds(seconds)),
            client_id: Some(client.id.clone()),
            token_endpoint: Some(token_endpoint.to_owned()),
            client: Client {
                auth: client.auth,
                secret: client.secret.clone(),
                scope: self
                    .scope
                    .map(|scope| scopes([scope.as_str()]))
                    .or(asked)
                    .filter(|scope| !scope.is_empty()),
                step_up: None,
                revocation_endpoint: None,
            },
            tenant: None,
            email: None,
            api_url: None,
        })
    }
}

/// Registers the app `name` with the authorization server (RFC 7591).
pub(super) fn register(
    name: &str,
    resource: &str,
    metadata: &OAuthMetadata,
    redirect_uri: &str,
    custom_server: bool,
) -> Result<Identity> {
    let url = metadata
        .registration_endpoint
        .as_deref()
        .ok_or(Error::ClientIdRequired)?;
    let supports = |method: &str| metadata.token_auth_methods.iter().any(|m| m == method);
    // Public unless the server says it takes no public clients.
    let method = if metadata.token_auth_methods.is_empty() || supports("none") {
        "none"
    } else if supports("client_secret_basic") {
        "client_secret_basic"
    } else if supports("client_secret_post") {
        "client_secret_post"
    } else {
        "none"
    };
    let mut payload = json!({
        "client_name": name,
        "application_type": "native",
        "redirect_uris": [redirect_uri],
        "grant_types": ["authorization_code", "refresh_token"],
        "response_types": ["code"],
        "token_endpoint_auth_method": method,
    });
    if !metadata.scope.is_empty() {
        payload["scope"] = metadata.scope.as_str().into();
    }
    let response = agent(Some(resource), custom_server)?
        .post(url)
        .header("Content-Type", "application/json")
        .header("Accept", "application/json")
        .send(&serde_json::to_vec(&payload)?[..])?;
    match response.status().as_u16() {
        200..=299 => {}
        // Closed to apps it does not know.
        401 | 403 | 404 | 405 => return Err(Error::ClientIdRequired),
        status => {
            return Err(Error::OAuth(format!(
                "dynamic client registration returned HTTP {status}; enter a client ID instead"
            )));
        }
    }

    #[derive(Deserialize)]
    struct Registered {
        client_id: String,
        #[serde(default)]
        client_secret: Option<SecretString>,
        #[serde(default)]
        token_endpoint_auth_method: Option<String>,
    }
    let registered: Registered = serde_json::from_slice(&read_bounded(response)?)?;
    let secret = registered
        .client_secret
        .filter(|s| !s.expose_secret().is_empty());
    let auth = match (registered.token_endpoint_auth_method.as_deref(), &secret) {
        // Nothing to prove itself with, whatever the method says.
        (Some("none"), _) | (_, None) => ClientAuth::None,
        (Some("client_secret_basic"), _) => ClientAuth::Basic,
        (Some("client_secret_post"), _) => ClientAuth::Post,
        (Some(_), _) => return Err(Error::ClientIdRequired),
        // RFC 7591 section 2 defaults to basic.
        (None, _) if supports("client_secret_post") && !supports("client_secret_basic") => {
            ClientAuth::Post
        }
        (None, _) => ClientAuth::Basic,
    };
    Identity::new(&registered.client_id, auth, secret)
}
