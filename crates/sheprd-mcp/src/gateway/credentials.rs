//! Refresh under a process lock. Re-read after acquiring it, including on a 401.
use super::{Auth, Config, Error, Record, Result, Settings, TokenId, app, keys};
use crate::client::{Owner, SavedCredential, oauth};
use chrono::Utc;
use secrecy::{ExposeSecret, SecretString};
use sheprd_credentials::{Entry, Store};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

pub struct PendingSignIn {
    owner: &'static Owner,
    record: Record,
    sign_out: Option<Uuid>,
    // Scopes asked for because a server refused a call without them.
    step_up: Option<String>,
    flow: oauth::PendingOAuth,
}
impl PendingSignIn {
    pub fn authorize_url(&self) -> &str {
        &self.flow.authorize_url
    }
    /// Sets what the browser shows when it returns. An empty server name and
    /// a missing link come from the record.
    pub fn with_return_page(mut self, mut page: oauth::ReturnPage) -> Self {
        if page.server.is_empty() {
            page.server.clone_from(&self.record.server.name);
        }
        // Only the ID: any web page can open such a link.
        page.link = (page.link.take()).or_else(|| {
            let scheme = self.owner.scheme?;
            Some(format!("{scheme}://mcp?server={}", self.record.id))
        });
        page.owner = self.owner;
        self.flow = self.flow.with_return_page(page);
        self
    }
}

pub(super) type Vault = BTreeMap<String, SavedCredential>;
pub(super) const fn entry(owner: &Owner) -> Entry<Error> {
    Entry {
        service: owner.keyring,
        account: "servers",
        label: owner.keyring_label,
        file: c"mcp-credentials",
        validate: |raw| {
            if raw.expose_secret().len() <= sheprd_credentials::LIMIT {
                Ok(())
            } else {
                Err(Error::Limit)
            }
        },
    }
}
pub(super) fn check(token: &str) -> Result<()> {
    if token.trim().is_empty() || token.len() > 8192 || token.chars().any(char::is_control) {
        return Err(Error::SignIn);
    }
    Ok(())
}
/// A sign-in on its way out.
pub struct SignedIn {
    endpoint: String,
    credential: SavedCredential,
}
impl SignedIn {
    /// Has the service end it, so that no copy of its tokens works. Asks over
    /// the network. `false` if the service has no way to be told.
    pub fn revoke(self) -> Result<bool> {
        Ok(oauth::revoke(&self.endpoint, &self.credential)?)
    }
}

fn has_sign_in(settings: &Settings, vault: &Vault, r: &Record) -> Result<bool> {
    if r.shared && r.server.auth == Auth::Oauth && r.home != settings.member {
        let key = format!("{}-{}-{}", r.key()?, settings.fleet, r.home);
        return Ok(
            matches!(vault.get(&key),Some(SavedCredential::OAuth{expires_at:Some(exp),..}) if *exp>Utc::now()),
        );
    }
    if r.server.auth == Auth::ClientCredentials {
        return Ok(app::client_secret(vault, r)?.is_some() && !app::unconfirmed(vault, r)?);
    }
    Ok(vault.get(&r.key()?).is_some_and(|saved| {
        // The server asked for more access than this sign-in has.
        app::step_up(saved).is_none()
            && (r.server.auth != Auth::Oauth || app::check_sign_in(vault, r, saved).is_ok())
    }))
}

impl Config {
    pub(super) fn vault(&self) -> Result<(Store, Vault)> {
        let store = Store::for_owner(self.read()?.allow_plaintext, self.owner.signed);
        let vault =
            match sheprd_credentials::read_entry(store, &entry(self.owner), &self.directory)? {
                Some(raw) => serde_json::from_str(raw.expose_secret())?,
                None => Vault::new(),
            };
        Ok((store, vault))
    }
    pub(super) fn persist(&self, store: Store, vault: Vault) -> Result<()> {
        let encoded = if vault.is_empty() {
            None
        } else {
            Some(SecretString::from(serde_json::to_string(&vault)?))
        };
        sheprd_credentials::save_entry(
            store,
            &entry(self.owner),
            &self.directory,
            encoded.as_ref(),
        )?;
        let _ = sheprd_client::settings_files::replace(&self.directory.join("mcp-revision"), "");
        Ok(())
    }
    pub fn save_secret(&self, r: &Record, secret: SecretString) -> Result<()> {
        r.server.check_command()?;
        if !r.server.secret_env.is_empty() {
            let env: BTreeMap<String, SecretString> = serde_json::from_str(secret.expose_secret())?;
            if env.len() != r.server.secret_env.len() {
                return Err(Error::Invalid);
            }
            for name in &r.server.secret_env {
                check(env.get(name).ok_or(Error::Invalid)?.expose_secret())?;
            }
        } else if !matches!(r.server.auth, Auth::Header | Auth::Bearer) {
            return Err(Error::Invalid);
        } else if r.server.auth == Auth::Header && keys::single(&r.server).is_none() {
            // Several values need their names: `save_keys`.
            return Err(Error::Invalid);
        } else {
            check(secret.expose_secret())?;
        }
        self.save_api_key(r, secret)
    }
    pub(super) fn save_api_key(&self, r: &Record, secret: SecretString) -> Result<()> {
        let _lock = self.lock("mcp.lock")?;
        self.save_locked(
            r,
            SavedCredential::ApiKey {
                token: secret,
                api_url: r.server.url.clone(),
                label: None,
                organization: None,
            },
        )
    }
    pub fn start_sign_in(&self, r: &Record) -> Result<PendingSignIn> {
        let url = r.server.url.as_deref().ok_or(Error::Invalid)?;
        if r.server.auth != Auth::Oauth {
            return Err(Error::Changed);
        }
        let settings = self.require_current(r)?;
        let vault = self.vault()?.1;
        let client = app::oauth_app(&vault, r)?;
        let step_up = vault.get(&r.key()?).and_then(app::step_up);
        let flow = oauth::sign_in_for(self.owner, url, &client, step_up.as_deref())?;
        Ok(PendingSignIn {
            owner: self.owner,
            record: r.clone(),
            step_up,
            sign_out: settings.sign_outs.get(&r.id).copied(),
            flow,
        }
        .with_return_page(oauth::ReturnPage::of(self.owner)))
    }
    pub fn finish_sign_in(
        &self,
        r: &Record,
        pending: PendingSignIn,
        cancel: impl Fn() -> bool,
    ) -> Result<()> {
        if pending.record != *r
            || self.require_current(r)?.sign_outs.get(&r.id).copied() != pending.sign_out
        {
            return Err(Error::Changed);
        }
        let mut credential = pending.flow.wait_and_exchange(&cancel)?;
        check(credential.bearer().expose_secret())?;
        credential.bind(r.server.url.clone().ok_or(Error::Invalid)?);
        let _lock = self.lock("mcp.lock")?;
        let mut settings = self.require_current(r)?;
        if cancel() || settings.sign_outs.get(&r.id).copied() != pending.sign_out {
            return Err(Error::Changed);
        }
        let (store, previous) = self.vault()?;
        if let Some(client) = app::client_mut(&mut credential) {
            // Keep what was asked for and not granted, so a server that wants
            // it again does not start another sign-in.
            client.scope = app::union(client.scope.as_deref(), pending.step_up.as_deref());
            client.step_up = None;
            if let Some(secret) = app::client_secret(&previous, r)? {
                client.secret = Some(secret);
            }
        }
        if !r.shared || r.home == settings.member {
            return self.save_locked(r, credential);
        }

        // Validate the transfer first. Publish it only once we have a usable
        // local credential. Both writes and any rollback hold mcp.lock.
        let mut next = r.clone();
        next.home.clone_from(&settings.member);
        settings.put(Some(r), next)?;
        let text = settings.encode()?;
        let mut vault = previous.clone();
        let prefix = format!("{}-", r.id);
        let client_key = app::client_key(r)?;
        vault.retain(|key, _| !key.starts_with(&prefix) || *key == client_key);
        vault.insert(r.key()?, credential);
        self.persist(store, vault)?;
        if let Err(error) = sheprd_client::settings_files::replace(&self.path(), &text) {
            self.persist(store, previous)?;
            return Err(error.into());
        }
        Ok(())
    }
    pub(super) fn require_current(&self, r: &Record) -> Result<Settings> {
        let settings = self.read()?;
        if settings.find(&r.server.name)? != r || !settings.trusted(r) {
            return Err(Error::Changed);
        }
        Ok(settings)
    }
    fn save_locked(&self, r: &Record, credential: SavedCredential) -> Result<()> {
        self.require_current(r)?;
        let (store, mut vault) = self.vault()?;
        if !r.server.secret_env.is_empty() {
            self.stop_processes(r.id)?;
        }
        vault.insert(r.key()?, credential);
        self.persist(store, vault)
    }
    // Called under the settings write lock, before publishing the new target.
    // Remove every historical binding and borrowed grant for the affected UUID.
    // Returns the store and what it held if this changed it.
    pub(super) fn purge_changed(
        &self,
        before: &Settings,
        after: &Settings,
    ) -> Result<Option<(Store, Vault)>> {
        let mut purge = Vec::new();
        for old in before.active().filter(|r| r.server.requires_secret()) {
            let new = after.active().find(|r| r.id == old.id);
            let obsolete = match new {
                None => true,
                Some(next) => {
                    old.key()? != next.key()?
                        || (old.shared
                            && old.server.auth == Auth::Oauth
                            // Detaching a home keeps its own sign-in local.
                            // Borrowed grants always belong to the old fleet.
                            && (next.shared || old.home != before.member)
                            && (old.home != next.home
                                || before.fleet != after.fleet
                                || before.member != after.member))
                }
            };
            if !old.server.secret_env.is_empty()
                && (obsolete || new.is_some_and(|r| !r.server.enabled || !after.trusted(r)))
            {
                self.stop_processes(old.id)?;
            }
            if obsolete {
                let kept = match new {
                    Some(next) if app::same_client(&old.server, &next.server) => {
                        Some((app::client_key(old)?, app::client_key(next)?))
                    }
                    _ => None,
                };
                purge.push((format!("{}-", old.id), kept));
            }
        }
        self.purge(&purge)
    }
    // Erases every entry under each prefix, except a client secret that moves
    // from its old key to its new one.
    fn purge(
        &self,
        entries: &[(String, Option<(String, String)>)],
    ) -> Result<Option<(Store, Vault)>> {
        if entries.is_empty() {
            return Ok(None);
        }
        let (store, previous) = self.vault()?;
        let mut vault = previous.clone();
        for (prefix, kept) in entries {
            let secret = kept
                .as_ref()
                .and_then(|(from, to)| Some((to.clone(), vault.remove(from)?)));
            vault.retain(|key, _| !key.starts_with(prefix));
            vault.extend(secret);
        }
        if vault.keys().eq(previous.keys()) {
            return Ok(None);
        }
        self.persist(store, vault)?;
        Ok(Some((store, previous)))
    }
    pub fn forget(&self, r: &Record) -> Result<()> {
        self.forget_at(r, None)
    }
    pub fn forget_at(&self, r: &Record, revision: Option<&str>) -> Result<()> {
        let _lock = self.lock("mcp.lock")?;
        self.forget_locked(r, revision)
    }
    fn forget_locked(&self, r: &Record, revision: Option<&str>) -> Result<()> {
        let settings = self.read()?;
        if let Some(expected) = revision
            && (!settings.trusted(r) || settings.revision(r)? != expected)
        {
            return Err(Error::Changed);
        }
        if settings.find(&r.server.name)? != r {
            return Err(Error::Changed);
        }
        if !r.server.secret_env.is_empty() {
            self.stop_processes(r.id)?;
        }
        if r.server.auth == Auth::Oauth {
            self.edit_locked(|s| {
                s.sign_outs.insert(r.id, Uuid::new_v4());
                if r.shared && r.home != s.member {
                    s.approved.remove(&r.key()?);
                }
                Ok(())
            })?;
        }
        // Signing out ends the person's session. The secret of their own app
        // is not part of it, unless it is all there is to sign in with.
        let kept = if r.server.auth == Auth::Oauth {
            let key = app::client_key(r)?;
            Some((key.clone(), key))
        } else {
            None
        };
        self.purge(&[(format!("{}-", r.id), kept)])?;
        Ok(())
    }
    pub fn signed_in(&self, r: &Record) -> Result<bool> {
        if !r.server.requires_secret() {
            return Ok(true);
        }
        has_sign_in(&self.read()?, &self.vault()?.1, r)
    }
    /// The servers in use that [`Self::signed_in`] holds for, with the
    /// credential store read once for all of them.
    pub fn all_signed_in(&self) -> Result<BTreeSet<Uuid>> {
        let settings = self.read()?;
        let vault = if settings.active().any(|r| r.server.requires_secret()) {
            self.vault()?.1
        } else {
            Vault::new()
        };
        let mut found = BTreeSet::new();
        for r in settings.active() {
            if !r.server.requires_secret() || has_sign_in(&settings, &vault, r)? {
                found.insert(r.id);
            }
        }
        Ok(found)
    }
    /// Forgets the sign-in of `r`, and hands it over to [`SignedIn::revoke`].
    /// `None` for one that is not the browser's, or kept on another computer.
    pub fn sign_out(&self, r: &Record) -> Result<Option<SignedIn>> {
        // A refresh under way ends first, in any process: it would trade the
        // tokens for ones that nobody then revokes.
        let _refresh = self.lock(&format!("mcp-{}-refresh.lock", r.id))?;
        let _lock = self.lock("mcp.lock")?;
        let ours = r.server.auth == Auth::Oauth && !(r.shared && r.home != self.read()?.member);
        let credential = if ours {
            self.vault()?.1.remove(&r.key()?)
        } else {
            None
        };
        self.forget_locked(r, None)?;
        Ok(credential
            .zip(r.server.url.clone())
            // One saved for another address is not sent to this one.
            .filter(|(credential, url)| credential.api_url() == Some(url.as_str()))
            .map(|(credential, endpoint)| SignedIn {
                endpoint,
                credential,
            }))
    }
    pub(super) fn credential(
        &self,
        r: &Record,
        rejected: Option<TokenId>,
    ) -> Result<Option<SavedCredential>> {
        if !r.server.requires_secret() {
            return Ok(None);
        }
        r.server.check_command()?;
        let settings = self.require_current(r)?;
        if r.shared && r.server.auth == Auth::Oauth && r.home != settings.member {
            return self.borrowed(&settings, r, rejected).map(Some);
        }
        // Serialize rotation for this sign-in across daemon and fallback
        // processes, without keeping the settings lock during network I/O.
        let _refresh = if matches!(r.server.auth, Auth::Oauth | Auth::ClientCredentials) {
            Some(self.lock(&format!("mcp-{}-refresh.lock", r.id))?)
        } else {
            None
        };
        let key = r.key()?;
        let (saved, vault) = {
            let _lock = self.lock("mcp.lock")?;
            self.require_current(r)?;
            let (_, mut vault) = self.vault()?;
            (vault.remove(&key), vault)
        };
        let secret = app::client_secret(&vault, r)?;
        let usable = saved
            .as_ref()
            .filter(|saved| saved.api_url() == r.server.url.as_deref());
        if let Some(saved) = usable
            && r.server.auth == Auth::Oauth
        {
            app::check_sign_in(&vault, r, saved)?;
        }
        if let Some(saved) = usable
            && !TokenId::needs_refresh(saved, rejected)
        {
            return Ok(Some(saved.clone()));
        }
        let mut fresh = match r.server.auth {
            Auth::Oauth => {
                oauth::refresh(usable.ok_or(Error::SignIn)?, true, r.server.url.as_deref())
                    .map_err(|_| Error::SignIn)?
            }
            Auth::ClientCredentials => app::mint(self.owner, r, app::oauth_app(&vault, r)?)?,
            Auth::None | Auth::Bearer | Auth::Header => return Err(Error::SignIn),
        };
        let _lock = self.lock("mcp.lock")?;
        // Preserve a rotated refresh token across a concurrent rename or
        // disable. Sign-out, retargeting and removal erase this binding.
        let (store, mut vault) = self.vault()?;
        let current = vault.get(&key);
        if current.is_none() && r.server.auth == Auth::Oauth {
            return Err(Error::SignIn);
        }
        if current.map(TokenId::of) != saved.as_ref().map(TokenId::of) {
            return Err(Error::Changed);
        }
        let latest = app::client_secret(&vault, r)?;
        if r.server.auth == Auth::ClientCredentials {
            // Signed out, or a new secret was saved, during the request.
            if latest.as_ref().map(ExposeSecret::expose_secret)
                != secret.as_ref().map(ExposeSecret::expose_secret)
            {
                return Err(Error::Changed);
            }
        } else if let Some(client) = app::client_mut(&mut fresh) {
            // Either may have been saved during the request.
            if let Some(SavedCredential::OAuth { client: now, .. }) = current {
                client.step_up.clone_from(&now.step_up);
                // A reply names what was granted, not what was refused.
                client.scope = app::union(client.scope.as_deref(), now.scope.as_deref());
            }
            if latest.is_some() {
                client.secret = latest;
            }
        }
        vault.insert(key, fresh.clone());
        self.persist(store, vault)?;
        // Never release the result to a caller whose approval changed.
        self.require_current(r)?;
        Ok(Some(fresh))
    }
}

// The saved record is the entry the vault's auto-capture binds: header,
// bearer and env secrets replicate, an OAuth session with a refresh token
// makes the record a brokered lease, and removing every server clears it.
// Discovery uses the same bindings as a registered sink, without the
// process-wide registration other tests share.
#[cfg(all(test, unix))]
mod vault_capture {
    #![allow(clippy::unwrap_used)]
    use super::{Config, SavedCredential, Store, Vault};
    use secrecy::SecretString;
    use sheprd_credentials::vault::auto_capture::{
        CapturePolicy, CredentialClass, discover_existing_credentials,
    };
    use std::os::unix::fs::PermissionsExt as _;

    fn captured(config: &Config) -> Option<CapturePolicy> {
        discover_existing_credentials(&config.directory, "desktop", |_| Store::File)
            .unwrap()
            .into_iter()
            .find(|policy| policy.name == "SHEPRD_MCP_CREDENTIALS")
    }

    #[test]
    fn secrets_replicate_oauth_is_brokered_and_removal_clears() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let config = Config::at(dir.path().to_owned());
        let mut vault = Vault::new();
        vault.insert(
            "bearer".into(),
            SavedCredential::ApiKey {
                token: SecretString::from("static-bearer"),
                organization: None,
                label: None,
                api_url: None,
            },
        );
        config.persist(Store::File, vault.clone()).unwrap();
        let policy = captured(&config).unwrap();
        assert_eq!(policy.feature, "mcp");
        assert_eq!(policy.class, CredentialClass::StaticSecret);

        vault.insert(
            "oauth".into(),
            SavedCredential::OAuth {
                access_token: SecretString::from("access"),
                refresh_token: Some(SecretString::from("refresh")),
                expires_at: None,
                client_id: None,
                token_endpoint: None,
                client: Default::default(),
                tenant: None,
                email: None,
                api_url: None,
            },
        );
        config.persist(Store::File, vault).unwrap();
        assert_eq!(
            captured(&config).unwrap().class,
            CredentialClass::RotatingOAuth {
                refresh_owner: "desktop".into(),
            }
        );

        config.persist(Store::File, Vault::new()).unwrap();
        assert!(captured(&config).is_none());
    }
}
