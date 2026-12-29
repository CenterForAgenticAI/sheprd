//! A person's own OAuth app: its secret, its own tokens, and the scopes a
//! server asks for after a sign-in.
use super::{
    Auth, Config, Error, Record, Result, Server,
    credentials::{Vault, check},
};
use crate::client::{
    self, Client, ClientAuth, Owner, SavedCredential, oauth, oauth::SecretAddress,
};
use secrecy::{ExposeSecret, SecretString};

const MAX_SCOPE: usize = 4096;
const MAX_ADDRESS: usize = 2048;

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
/// The token endpoint the person confirmed for the saved secret, kept as its
/// label. Typing the secret again clears it.
fn secret_endpoint(vault: &Vault, r: &Record) -> Result<Option<String>> {
    Ok(match vault.get(&client_key(r)?) {
        Some(SavedCredential::ApiKey { label, .. }) => label.clone(),
        _ => None,
    })
}
/// Whether discovery would choose where the saved secret goes, and the person
/// has not agreed to an address yet.
pub(super) fn unconfirmed(vault: &Vault, r: &Record) -> Result<bool> {
    let typed = r.server.app.token_endpoint.as_deref();
    Ok(typed.is_none_or(|url| url.trim().is_empty())
        && client_secret(vault, r)?.is_some()
        && secret_endpoint(vault, r)?.is_none())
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
/// Whether a saved sign-in may be used. Renewing it sends the client secret to
/// the address it came from, which the person may not have agreed to since
/// they typed the secret again.
pub(super) fn check_sign_in(vault: &Vault, r: &Record, saved: &SavedCredential) -> Result<()> {
    let SavedCredential::OAuth { token_endpoint, .. } = saved else {
        return Ok(());
    };
    let address = token_endpoint.as_deref().unwrap_or_default();
    match oauth_app(vault, r)?.check_secret_endpoint(address) {
        // The new address is confirmed; only this sign-in is of the old one.
        Err(client::Error::SignInMoved) => Err(Error::SignIn),
        checked => Ok(checked?),
    }
}
/// Signs the app in as itself.
pub(super) fn mint(owner: &Owner, r: &Record, app: oauth::App) -> Result<SavedCredential> {
    let url = r.server.url.as_deref().ok_or(Error::Invalid)?;
    let mut fresh =
        oauth::client_credentials_for(owner, url, &app).map_err(|error| match error {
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
    /// Whether the person must confirm where the client secret of `r` goes.
    pub fn needs_secret_address(&self, r: &Record) -> Result<bool> {
        unconfirmed(&self.vault()?.1, r)
    }
    /// Asks the server where it would send the client secret. Sends neither
    /// the secret nor the client ID.
    pub fn find_secret_address(&self, r: &Record) -> Result<SecretAddress> {
        self.require_current(r)?;
        let url = r.server.url.as_deref().ok_or(Error::Invalid)?;
        let found = SecretAddress::find_for(self.owner, url, r.server.auth == Auth::Oauth)?;
        // The person has to be able to read it.
        let long = |url: &str| url.len() > MAX_ADDRESS;
        if long(&found.token_endpoint) || found.authorization_endpoint.as_deref().is_some_and(long)
        {
            return Err(Error::Limit);
        }
        Ok(found)
    }
    /// Allows the client secret of `r` to go to `token_endpoint`, as shown to
    /// the person. A sign-in that then finds another one sends nothing.
    pub fn confirm_secret_address(&self, r: &Record, token_endpoint: &str) -> Result<()> {
        let _lock = self.lock("mcp.lock")?;
        self.require_current(r)?;
        let (store, mut vault) = self.vault()?;
        if !unconfirmed(&vault, r)? {
            return Err(Error::Changed);
        }
        let Some(SavedCredential::ApiKey { label, .. }) = vault.get_mut(&client_key(r)?) else {
            return Err(Error::NeedsClientSecret);
        };
        *label = Some(token_endpoint.to_owned());
        self.persist(store, vault)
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
