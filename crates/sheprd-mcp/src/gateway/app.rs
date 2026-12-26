//! A person's own OAuth app: its secret, its own tokens, and the scopes a
//! server asks for after a sign-in.
use super::{
    Auth, Config, Error, Record, Result, Server,
    credentials::{Vault, check},
};
use crate::client::{self, Client, ClientAuth, SavedCredential, oauth};
use secrecy::{ExposeSecret, SecretString};

const MAX_SCOPE: usize = 4096;

/// Under the record's own prefix, so whatever erases its sign-in finds it.
pub(super) fn client_key(r: &Record) -> Result<String> {
    Ok(format!("{}-client", r.key()?))
}
fn uses_secret(server: &Server) -> bool {
    matches!(server.auth, Auth::Oauth | Auth::ClientCredentials)
        && server.app.client_auth != ClientAuth::None
}
/// Whether a secret typed for `old` goes to the same client at the same place
/// under `new`. Editing only the scope or the callback keeps it.
pub(super) fn same_client(old: &Server, new: &Server) -> bool {
    uses_secret(new)
        && old.url == new.url
        && old.client_id == new.client_id
        && old.app.client_auth == new.app.client_auth
        && old.app.token_endpoint == new.app.token_endpoint
}
pub(super) fn client_secret(vault: &Vault, r: &Record) -> Result<Option<SecretString>> {
    if !uses_secret(&r.server) {
        return Ok(None);
    }
    Ok(vault
        .get(&client_key(r)?)
        .filter(|saved| saved.api_url() == r.server.url.as_deref())
        .map(|saved| saved.bearer().clone()))
}
/// The token endpoint that accepted the saved secret, kept as its label.
fn secret_endpoint(vault: &Vault, r: &Record) -> Result<Option<String>> {
    Ok(match vault.get(&client_key(r)?) {
        Some(SavedCredential::ApiKey { label, .. }) => label.clone(),
        _ => None,
    })
}
/// Binds the saved secret to the endpoint that just accepted it. Typing the
/// secret again is what allows another one.
pub(super) fn bind_secret(vault: &mut Vault, r: &Record, accepted: &SavedCredential) -> Result<()> {
    if let SavedCredential::OAuth {
        token_endpoint: Some(endpoint),
        ..
    } = accepted
        && let Some(SavedCredential::ApiKey { label, .. }) = vault.get_mut(&client_key(r)?)
    {
        label.get_or_insert_with(|| endpoint.clone());
    }
    Ok(())
}
pub(super) fn oauth_app(vault: &Vault, r: &Record) -> Result<oauth::App> {
    let server = &r.server;
    let client_secret = client_secret(vault, r)?;
    if uses_secret(server) && client_secret.is_none() {
        return Err(Error::NeedsClientSecret);
    }
    let app = server.app.clone();
    Ok(oauth::App {
        client_id: server.client_id.clone(),
        client_secret,
        client_auth: app.client_auth,
        scope: app.scope,
        authorization_endpoint: app.authorization_endpoint,
        token_endpoint: app.token_endpoint,
        callback_url: app.callback_url,
        secret_endpoint: secret_endpoint(vault, r)?,
    })
}
/// Signs the app in as itself.
pub(super) fn mint(r: &Record, app: oauth::App) -> Result<SavedCredential> {
    let url = r.server.url.as_deref().ok_or(Error::Invalid)?;
    let mut fresh = oauth::client_credentials(url, &app).map_err(|error| match error {
        // No person signs in here. Network and server errors keep their own
        // text, so nobody replaces a secret that works.
        client::Error::Authentication | client::Error::TokenRejected(400 | 401 | 403) => {
            Error::ClientRefused
        }
        other => other.into(),
    })?;
    check(fresh.bearer().expose_secret())?;
    fresh.bind(url.to_owned());
    if let Some(client) = client_mut(&mut fresh) {
        client.secret = app.client_secret;
    }
    Ok(fresh)
}
pub(super) fn client_mut(credential: &mut SavedCredential) -> Option<&mut Client> {
    match credential {
        SavedCredential::OAuth { client, .. } => Some(client),
        SavedCredential::ApiKey { .. } => None,
    }
}

/// Every scope in `a`, then those only in `b`.
pub(super) fn union(a: Option<&str>, b: Option<&str>) -> Option<String> {
    let mut all: Vec<&str> = Vec::new();
    for scope in a.into_iter().chain(b).flat_map(str::split_whitespace) {
        if !all.contains(&scope) {
            all.push(scope);
        }
    }
    (!all.is_empty()).then(|| all.join(" "))
}
/// The scopes the next sign-in asks for beside the usual ones: those `saved`
/// already has too, or signing in for one tool would lose another.
pub(super) fn step_up(saved: &SavedCredential) -> Option<String> {
    let SavedCredential::OAuth { client, .. } = saved else {
        return None;
    };
    let wanted = client.step_up.as_deref()?;
    union(client.scope.as_deref(), Some(wanted))
}

impl Config {
    /// Saves the secret of the server's own OAuth app, apart from its tokens.
    /// Signing out keeps it; removing or retargeting the server erases it.
    pub fn save_client_secret(&self, r: &Record, secret: SecretString) -> Result<()> {
        if !uses_secret(&r.server) {
            return Err(Error::Invalid);
        }
        check(secret.expose_secret())?;
        let _lock = self.lock("mcp.lock")?;
        self.require_current(r)?;
        let (store, mut vault) = self.vault()?;
        let key = r.key()?;
        if r.server.auth == Auth::ClientCredentials {
            // Prove the new secret, rather than a token the old one got.
            vault.remove(&key);
        } else if let Some(client) = vault.get_mut(&key).and_then(client_mut) {
            // The next refresh reads the secret from the sign-in.
            client.secret = Some(secret.clone());
        }
        vault.insert(
            client_key(r)?,
            SavedCredential::ApiKey {
                token: secret,
                api_url: r.server.url.clone(),
                label: None,
                organization: None,
            },
        );
        self.persist(store, vault)
    }
    /// Whether `r` still needs its client secret before it can sign in.
    pub fn needs_client_secret(&self, r: &Record) -> Result<bool> {
        Ok(uses_secret(&r.server) && client_secret(&self.vault()?.1, r)?.is_none())
    }
    /// Whether a server refused a call for lack of access, so that `r` needs a
    /// new sign-in although it has one.
    pub fn needs_access(&self, r: &Record) -> Result<bool> {
        Ok(r.server.auth == Auth::Oauth
            && self
                .vault()?
                .1
                .get(&r.key()?)
                .is_some_and(|saved| step_up(saved).is_some()))
    }
    /// Remembers the scopes a server asked for, so the next sign-in requests
    /// them. The current token stays: it still serves other calls.
    pub(super) fn insufficient_scope(&self, r: &Record, scope: &str) -> Error {
        match self.ask_for(r, scope) {
            Ok(true) => Error::MoreAccess,
            Ok(false) => Error::AccessDenied,
            Err(error) => error,
        }
    }
    // Whether another sign-in on this computer could help.
    fn ask_for(&self, r: &Record, scope: &str) -> Result<bool> {
        if r.server.auth != Auth::Oauth {
            return Ok(false);
        }
        let _lock = self.lock("mcp.lock")?;
        let settings = self.require_current(r)?;
        if r.shared && r.home != settings.member {
            return Ok(false);
        }
        let (store, mut vault) = self.vault()?;
        let Some(client) = vault.get_mut(&r.key()?).and_then(client_mut) else {
            return Err(Error::SignIn);
        };
        // `scope` also holds what a sign-in asked for and did not get. Asking
        // for that again would send the person round in circles.
        let asked = client.scope.as_deref().unwrap_or_default();
        let missing: Vec<_> = scope
            .split_whitespace()
            .filter(|scope| !asked.split_whitespace().any(|known| known == *scope))
            .collect();
        if missing.is_empty() {
            return Ok(false);
        }
        let wanted = union(client.step_up.as_deref(), Some(&missing.join(" ")));
        if wanted.as_ref().is_some_and(|scope| scope.len() > MAX_SCOPE) {
            return Err(Error::Limit);
        }
        if client.step_up != wanted {
            client.step_up = wanted;
            self.persist(store, vault)?;
        }
        Ok(true)
    }
}
