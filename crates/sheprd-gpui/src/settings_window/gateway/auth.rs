//! How the form's server signs in: its API keys and its own OAuth app, and
//! which typed secrets a save has to store.
use super::{
    Page,
    form::{AUTHORIZE_URL, CALLBACK, CLIENT, CLIENT_SECRET, SCOPE, SECRET, TOKEN_URL, URL},
};
use crate::{i18n::fl, search_input::SearchInput, settings_window::SettingsWindow};
use gpui::{prelude::*, *};
use secrecy::SecretString;
use sheprd_mcp::{
    client::{
        oauth::{ClientAuth, validate_callback_url},
        validate_mcp_url,
    },
    gateway::{App as OauthApp, Auth, Config, Keys, Record, Server, secret_param, valid_header},
};
use std::collections::BTreeMap;

/// A secret header or URL parameter: its name and its masked value.
pub(in crate::settings_window) struct Key {
    /// Sent in the URL rather than as a header.
    pub(in crate::settings_window) param: bool,
    pub(in crate::settings_window) name: Entity<SearchInput>,
    pub(in crate::settings_window) value: Entity<SearchInput>,
}

impl Key {
    fn read(&self, cx: &App) -> (String, String) {
        let text = |input: &Entity<SearchInput>| input.read(cx).text().trim().to_owned();
        (text(&self.name), text(&self.value))
    }
}

/// What the form's typed secrets are, and so where they are stored.
#[derive(Clone)]
pub(in crate::settings_window) enum Secrets {
    /// A bearer token, or a command's environment as JSON.
    Value(SecretString),
    Keys(Keys),
    /// The secret of the server's own OAuth app.
    Client(SecretString),
}

impl Secrets {
    /// Saves for `r` as stored: its binding names the saved entry.
    pub(in crate::settings_window) fn save(
        self,
        config: &Config,
        r: &Record,
    ) -> sheprd_mcp::gateway::Result<()> {
        match self {
            Self::Value(secret) => config.save_secret(r, secret),
            Self::Keys(keys) => config.save_keys(r, keys),
            Self::Client(secret) => config.save_client_secret(r, secret),
        }
    }
}

/// Splits `raw` into the URL without its secret parameters, and those
/// parameters with their values. None if no parameter holds a secret.
pub(in crate::settings_window) fn take_secret_params(
    raw: &str,
) -> Option<(String, Vec<(String, String)>)> {
    let (base, query) = raw.split_once('?')?;
    let (query, fragment) = match query.split_once('#') {
        Some((query, fragment)) => (query, Some(fragment)),
        None => (query, None),
    };
    let mut kept = Vec::new();
    let mut taken = Vec::new();
    for part in query.split('&') {
        // Keys pasted from a dashboard often hold a bare `+`, never a space.
        let plain = part.replace('+', "%2B");
        match url::form_urlencoded::parse(plain.as_bytes()).next() {
            Some((name, value)) if !value.is_empty() && secret_param(&name) => {
                taken.push((name.into_owned(), value.into_owned()));
            }
            _ => kept.push(part),
        }
    }
    if taken.is_empty() {
        return None;
    }
    let mut url = base.to_owned();
    if !kept.is_empty() {
        url.push('?');
        url.push_str(&kept.join("&"));
    }
    if let Some(fragment) = fragment {
        url.push('#');
        url.push_str(fragment);
    }
    Some((url, taken))
}

impl Page {
    /// Whether `r` cannot sign in before its client secret is entered here.
    /// A sign-in kept on another computer needs no secret on this one.
    pub(in crate::settings_window) fn wants_client_secret(&self, r: &Record) -> bool {
        self.needs_client.contains(&r.id) && !self.waits_for_home(r)
    }

    pub(super) fn waits_for_home(&self, r: &Record) -> bool {
        r.server.auth == Auth::Oauth && r.shared && r.home != self.settings.member
    }

    fn optional(&self, field: usize, cx: &App) -> Option<String> {
        Some(self.text(field, cx)).filter(|text| !text.is_empty())
    }

    /// Fills in how `server` signs in, or says what to correct first.
    pub(super) fn read_auth(&self, server: &mut Server, cx: &App) -> Result<(), String> {
        server.auth = self.auth;
        match self.auth {
            Auth::Header => self.read_keys(server, cx),
            Auth::Oauth => self.read_oauth(server, cx),
            Auth::ClientCredentials => {
                server.client_id = self.optional(CLIENT, cx);
                if server.client_id.is_none() {
                    return Err(fl!("settings-mcp-need-client"));
                }
                server.app = OauthApp {
                    client_auth: self.form.client_auth,
                    scope: self.scope(cx),
                    token_endpoint: self.endpoint(TOKEN_URL, cx)?,
                    ..OauthApp::default()
                };
                Ok(())
            }
            Auth::Bearer | Auth::None => Ok(()),
        }
    }

    /// Whether anything about the person's own OAuth app was entered.
    pub(super) fn has_own_app(&self, cx: &App) -> bool {
        self.auth == Auth::Oauth
            && [
                CLIENT,
                CLIENT_SECRET,
                SCOPE,
                AUTHORIZE_URL,
                TOKEN_URL,
                CALLBACK,
            ]
            .iter()
            .any(|&field| !self.text(field, cx).is_empty())
    }

    fn scope(&self, cx: &App) -> Option<String> {
        let scope = self.text(SCOPE, cx);
        let scope: Vec<&str> = scope.split_whitespace().collect();
        (!scope.is_empty()).then(|| scope.join(" "))
    }

    fn endpoint(&self, field: usize, cx: &App) -> Result<Option<String>, String> {
        let url = self.optional(field, cx);
        if url
            .as_deref()
            .is_some_and(|url| validate_mcp_url(url).is_err())
        {
            return Err(fl!("settings-mcp-bad-endpoint"));
        }
        Ok(url)
    }

    fn read_oauth(&self, server: &mut Server, cx: &App) -> Result<(), String> {
        server.client_id = self.optional(CLIENT, cx);
        let named = server.client_id.is_some();
        let typed = self.optional(CLIENT_SECRET, cx).is_some();
        let app = OauthApp {
            // Clearing the client ID drops the saved secret with it.
            client_auth: if typed || (self.form.client_kept && named) {
                self.form.client_auth
            } else {
                ClientAuth::None
            },
            scope: self.scope(cx),
            authorization_endpoint: self.endpoint(AUTHORIZE_URL, cx)?,
            token_endpoint: self.endpoint(TOKEN_URL, cx)?,
            callback_url: self.optional(CALLBACK, cx),
        };
        if app.authorization_endpoint.is_some() != app.token_endpoint.is_some() {
            return Err(fl!("settings-mcp-need-endpoints"));
        }
        if app
            .callback_url
            .as_deref()
            .is_some_and(|url| validate_callback_url(url).is_err())
        {
            return Err(fl!("settings-mcp-bad-callback"));
        }
        let own = typed || app.token_endpoint.is_some() || app.callback_url.is_some();
        if own && !named {
            return Err(fl!("settings-mcp-need-client"));
        }
        server.app = app;
        Ok(())
    }

    fn read_keys(&self, server: &mut Server, cx: &App) -> Result<(), String> {
        let mut headers: Vec<String> = Vec::new();
        for key in &self.form.keys {
            let (name, value) = key.read(cx);
            if name.is_empty() && value.is_empty() {
                continue;
            }
            if key.param {
                let visible = (1..=64).contains(&name.len())
                    && name.chars().all(|c| !c.is_control() && !c.is_whitespace());
                if !visible || server.params.contains(&name) {
                    return Err(fl!("settings-mcp-bad-param"));
                }
                let in_url = server
                    .url
                    .as_deref()
                    .and_then(|url| url::Url::parse(url).ok())
                    .is_some_and(|url| url.query_pairs().any(|(own, _)| own == name.as_str()));
                if in_url {
                    return Err(fl!("settings-mcp-param-in-url", name = name));
                }
                server.params.push(name);
            } else {
                if !valid_header(&name) || headers.iter().any(|own| own.eq_ignore_ascii_case(&name))
                {
                    return Err(fl!("settings-mcp-bad-header"));
                }
                headers.push(name);
            }
        }
        if headers.is_empty() && server.params.is_empty() {
            return Err(fl!("settings-mcp-need-key"));
        }
        // The binding covers which field holds a name, so an unchanged list
        // keeps its layout, and with it the saved values.
        if let Some(old) = self.editing.as_ref().map(|r| &r.server)
            && old.secret_headers().eq(headers.iter().map(String::as_str))
        {
            server.header.clone_from(&old.header);
            server.headers.clone_from(&old.headers);
            return Ok(());
        }
        let mut headers = headers.into_iter();
        server.header = headers.next();
        server.headers = headers.collect();
        Ok(())
    }

    /// Whether the saved client secret still serves `server`.
    fn keeps_client_secret(&self, server: &Server) -> bool {
        if !self.retargets(server) {
            return true;
        }
        self.editing.as_ref().is_some_and(|r| {
            let old = &r.server;
            !self.needs_client.contains(&r.id)
                && old.url == server.url
                && old.client_id == server.client_id
                && old.app.client_auth == server.app.client_auth
                && old.app.token_endpoint == server.app.token_endpoint
        })
    }

    /// The secrets typed for `server`. None keeps the saved ones, which only
    /// an unchanged target still has.
    pub(in crate::settings_window) fn secrets(
        &self,
        server: &Server,
        cx: &App,
    ) -> Result<Option<Secrets>, String> {
        let keep = !self.retargets(server);
        if !server.secret_env.is_empty() {
            return self.environment(keep, cx);
        }
        match server.auth {
            Auth::None => Ok(None),
            Auth::Bearer => match self.optional(SECRET, cx) {
                Some(token) => Ok(Some(Secrets::Value(token.into()))),
                None if keep => Ok(None),
                None => Err(fl!("settings-mcp-need-token")),
            },
            Auth::Header => self.keys(keep, cx),
            Auth::Oauth | Auth::ClientCredentials => {
                if server.app.client_auth == ClientAuth::None {
                    return Ok(None);
                }
                match self.optional(CLIENT_SECRET, cx) {
                    Some(secret) => Ok(Some(Secrets::Client(secret.into()))),
                    None if self.keeps_client_secret(server) => Ok(None),
                    None => Err(fl!("settings-mcp-need-client-secret")),
                }
            }
        }
    }

    fn keys(&self, keep: bool, cx: &App) -> Result<Option<Secrets>, String> {
        let mut keys = Keys::default();
        let mut typed = 0usize;
        let mut blank = false;
        for key in &self.form.keys {
            let (name, value) = key.read(cx);
            if name.is_empty() && value.is_empty() {
                continue;
            }
            if value.is_empty() {
                blank = true;
                continue;
            }
            typed += 1;
            let values = if key.param {
                &mut keys.params
            } else {
                &mut keys.headers
            };
            values.insert(name, SecretString::from(value));
        }
        if typed == 0 && keep {
            return Ok(None);
        }
        // The store replaces every value of a server at once.
        if blank || typed == 0 {
            return Err(fl!("settings-mcp-need-key-values"));
        }
        Ok(Some(Secrets::Keys(keys)))
    }

    fn environment(&self, keep: bool, cx: &App) -> Result<Option<Secrets>, String> {
        let values: BTreeMap<String, String> = self
            .form
            .secrets
            .iter()
            .map(|(name, value)| {
                (
                    name.read(cx).text().trim().to_owned(),
                    // Spaces can be part of a password.
                    value.read(cx).text().to_owned(),
                )
            })
            .filter(|(name, _)| !name.is_empty())
            .collect();
        if keep && values.values().all(String::is_empty) {
            return Ok(None);
        }
        // The store replaces every value of a server at once.
        if values.values().any(String::is_empty) {
            return Err(fl!("settings-mcp-need-values"));
        }
        serde_json::to_string(&values)
            .map(|text| Some(Secrets::Value(text.into())))
            .map_err(|error| error.to_string())
    }
}

impl SettingsWindow {
    pub(in crate::settings_window) fn set_gateway_auth(
        &mut self,
        auth: Auth,
        cx: &mut Context<Self>,
    ) {
        self.gateway.auth = auth;
        self.gateway.form.error = None;
        if auth == Auth::Header && self.gateway.form.keys.is_empty() {
            self.add_gateway_key(false, "", cx);
        }
        cx.notify();
    }

    pub(in crate::settings_window) fn add_gateway_key(
        &mut self,
        param: bool,
        name: &str,
        cx: &mut Context<Self>,
    ) {
        let key = Key {
            param,
            name: self.gateway_input("", false, cx),
            value: self.gateway_input("", true, cx),
        };
        key.name.update(cx, |input, cx| {
            input.set_label(&fl!("settings-mcp-key-name"), cx);
            input.set_text_quiet(name, cx);
        });
        key.value.update(cx, |input, cx| {
            input.set_placeholder_with(|| fl!("settings-mcp-key-value"), cx);
            input.set_label(&fl!("settings-mcp-key-value"), cx);
        });
        self.gateway.form.keys.push(key);
        let last = self.gateway.form.keys.len() - 1;
        self.set_gateway_key_place(last, param, cx);
    }

    pub(in crate::settings_window) fn set_gateway_key_place(
        &mut self,
        index: usize,
        param: bool,
        cx: &mut Context<Self>,
    ) {
        self.gateway.form.error = None;
        if let Some(key) = self.gateway.form.keys.get_mut(index) {
            key.param = param;
            let example = if param { "api_key" } else { "X-API-Key" }; // i18n: data
            key.name
                .update(cx, |input, cx| input.set_placeholder(example, cx));
        }
        cx.notify();
    }

    /// Moves every secret parameter in the URL, with its value, to a key.
    pub(in crate::settings_window) fn move_url_secrets(&mut self, cx: &mut Context<Self>) {
        let Some((url, taken)) = take_secret_params(&self.gateway.text(URL, cx)) else {
            return;
        };
        self.gateway.form.keys.retain(|key| {
            let (name, value) = key.read(cx);
            !(name.is_empty() && value.is_empty())
                && !(key.param && taken.iter().any(|(own, _)| *own == name))
        });
        for (name, value) in taken {
            self.add_gateway_key(true, &name, cx);
            if let Some(key) = self.gateway.form.keys.last() {
                key.value
                    .update(cx, |input, cx| input.set_text_quiet(&value, cx));
            }
        }
        if let Some(input) = self.gateway.fields.get(URL) {
            input.update(cx, |input, cx| input.set_text_quiet(&url, cx));
        }
        self.set_gateway_auth(Auth::Header, cx);
    }

    /// Starts a browser sign-in, or asks for the client secret it needs.
    pub(super) fn gateway_sign_in(&mut self, record: Record, cx: &mut Context<Self>) {
        // Moving a sign-in here needs the secret even while another
        // computer still holds the sign-in.
        if self.gateway.needs_client.contains(&record.id) {
            let server = record.server.clone();
            self.fill_gateway(Some(record), server, None, cx);
            self.gateway.form.advanced = true;
        } else {
            self.gateway_task(Self::gateway_connect_task(record), cx);
        }
    }
}
