//! Secret headers and URL parameters: how they are stored, sent and hidden.
use super::{Auth, Config, Error, Record, Result, Server, credentials::check};
use crate::client::SavedCredential;
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use secrecy::{ExposeSecret, SecretString};
use serde::Deserialize;
use std::collections::BTreeMap;
use zeroize::Zeroizing;

/// Values for a server's secret headers and URL parameters, by name.
#[derive(Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Keys {
    pub headers: BTreeMap<String, SecretString>,
    pub params: BTreeMap<String, SecretString>,
}

/// One secret header is stored as its plain value, as it was before servers
/// could have several.
pub(super) fn single(server: &Server) -> Option<&str> {
    server
        .header
        .as_deref()
        .filter(|_| server.headers.is_empty() && server.params.is_empty())
}
impl Keys {
    fn check(&self, server: &Server) -> Result<()> {
        if self.headers.len() != server.secret_headers().count()
            || self.params.len() != server.params.len()
        {
            return Err(Error::Invalid);
        }
        for name in server.secret_headers() {
            check(
                self.headers
                    .get(name)
                    .ok_or(Error::Invalid)?
                    .expose_secret(),
            )?;
        }
        for name in &server.params {
            check(self.params.get(name).ok_or(Error::Invalid)?.expose_secret())?;
        }
        Ok(())
    }
    fn encode(&self, server: &Server) -> Result<SecretString> {
        if let Some(name) = single(server) {
            return self.headers.get(name).cloned().ok_or(Error::Invalid);
        }
        let expose = |values: &BTreeMap<String, SecretString>| {
            values
                .iter()
                .map(|(name, value)| (name.clone(), value.expose_secret().into()))
                .collect::<serde_json::Map<_, _>>()
        };
        Ok(SecretString::from(serde_json::to_string(
            &serde_json::json!({
                "headers": expose(&self.headers),
                "params": expose(&self.params),
            }),
        )?))
    }
    fn load(server: &Server, saved: &SecretString) -> Result<Self> {
        let keys = match single(server) {
            Some(name) => Self {
                headers: [(name.to_owned(), saved.clone())].into(),
                params: BTreeMap::new(),
            },
            None => serde_json::from_str(saved.expose_secret()).map_err(|_| Error::SignIn)?,
        };
        keys.check(server).map_err(|_| Error::SignIn)?;
        Ok(keys)
    }
}
impl Config {
    /// Saves the values of every name in `Server::secret_headers` and `params`.
    pub fn save_keys(&self, r: &Record, keys: Keys) -> Result<()> {
        if r.server.auth != Auth::Header {
            return Err(Error::Invalid);
        }
        keys.check(&r.server)?;
        self.save_api_key(r, keys.encode(&r.server)?)
    }
}

/// How one request authenticates, and what its reply must never repeat.
pub(super) struct Sent {
    pub endpoint: Zeroizing<String>,
    pub headers: Vec<(String, SecretString)>,
    pub hidden: Vec<SecretString>,
}
impl Sent {
    pub fn new(server: &Server, credential: Option<&SavedCredential>) -> Result<Self> {
        let url = server.url.as_deref().ok_or(Error::Invalid)?;
        let mut sent = Self {
            endpoint: Zeroizing::new(url.to_owned()),
            headers: Vec::new(),
            hidden: Vec::new(),
        };
        let Some(credential) = credential else {
            return Ok(sent);
        };
        if server.auth != Auth::Header {
            let token = credential.bearer();
            check(token.expose_secret())?;
            sent.headers.push((
                "Authorization".into(),
                format!("Bearer {}", token.expose_secret()).into(),
            ));
            sent.hidden.push(token.clone());
            if let SavedCredential::OAuth { client, .. } = credential {
                sent.hidden.extend(client.secret.clone());
            }
            return Ok(sent);
        }
        let keys = Keys::load(server, credential.bearer())?;
        for (name, value) in keys.headers {
            // A server may repeat the token without its scheme.
            if name.eq_ignore_ascii_case("authorization")
                && let Some((_, token)) = value.expose_secret().split_once(' ')
                && !token.trim().is_empty()
            {
                sent.hidden.push(token.trim().into());
            }
            sent.hidden.push(value.clone());
            sent.headers.push((name, value));
        }
        if !keys.params.is_empty() {
            let mut url = url::Url::parse(url).map_err(|_| Error::Invalid)?;
            let encode = |text: &str| utf8_percent_encode(text, NON_ALPHANUMERIC).to_string();
            let mut query = Zeroizing::new(url.query().unwrap_or_default().to_owned());
            url.set_query(None);
            for (name, value) in keys.params {
                let encoded = Zeroizing::new(encode(value.expose_secret()));
                if !query.is_empty() {
                    query.push('&');
                }
                query.push_str(&encode(&name));
                query.push('=');
                query.push_str(&encoded);
                // Replies can repeat the URL as well as the value.
                sent.hidden.push(encoded.as_str().into());
                sent.hidden.push(value);
            }
            sent.endpoint = Zeroizing::new(format!("{url}?{}", query.as_str()));
        }
        Ok(sent)
    }
}
