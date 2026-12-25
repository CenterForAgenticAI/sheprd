//! The Add and Edit server form: its fields, and how they become a server.
use super::{
    Page, Place, Task,
    auth::{Key, take_secret_params},
};
use crate::{
    i18n::fl,
    search_input::{Changed, SearchInput},
    settings_window::{SettingsWindow, providers::provider_input},
};
use gpui::{prelude::*, *};
use sheprd_mcp::{
    client::{
        oauth::{CALLBACK_URL, ClientAuth},
        validate_api_url, validate_mcp_url, validate_server_url,
    },
    gateway::{Auth, Error, Preset, Record, Server, valid_name},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

pub(super) const NAME: usize = 0;
pub(in crate::settings_window) const URL: usize = 1;
pub(in crate::settings_window) const COMMAND: usize = 2;
pub(super) const AGENTS: usize = 3;
pub(super) const TOOLS: usize = 4;
pub(in crate::settings_window) const SECRET: usize = 5;
pub(super) const SEARCH: usize = 6;
pub(in crate::settings_window) const CLIENT: usize = 7;
pub(in crate::settings_window) const CLIENT_SECRET: usize = 8;
pub(in crate::settings_window) const SCOPE: usize = 9;
pub(in crate::settings_window) const AUTHORIZE_URL: usize = 10;
pub(in crate::settings_window) const TOKEN_URL: usize = 11;
pub(in crate::settings_window) const CALLBACK: usize = 12;

#[derive(Default)]
pub(in crate::settings_window) struct Form {
    pub(in crate::settings_window) open: bool,
    /// A URL rather than a command on this computer.
    pub(in crate::settings_window) remote: bool,
    pub(in crate::settings_window) advanced: bool,
    pub(in crate::settings_window) error: Option<String>,
    /// Environment variables kept in the credential store: a name and a
    /// masked value each.
    pub(in crate::settings_window) secrets: Vec<(Entity<SearchInput>, Entity<SearchInput>)>,
    /// Secret headers and URL parameters.
    pub(in crate::settings_window) keys: Vec<Key>,
    /// How the client secret is sent. Header or body, never none.
    pub(in crate::settings_window) client_auth: ClientAuth,
    /// The edited server's app has a client secret already.
    pub(in crate::settings_window) client_kept: bool,
    /// The callback address was just copied.
    pub(super) copied: bool,
    /// Environment variables an imported server keeps in the settings file.
    pub(super) env: BTreeMap<String, String>,
}

impl Page {
    pub(super) fn text(&self, field: usize, cx: &App) -> String {
        self.fields
            .get(field)
            .map(|input| input.read(cx).text().trim().to_owned())
            .unwrap_or_default()
    }

    fn list(&self, field: usize, cx: &App) -> BTreeSet<String> {
        self.text(field, cx)
            .split(',')
            .map(str::trim)
            .filter(|item| !item.is_empty())
            .map(str::to_owned)
            .collect()
    }

    /// The name to use while the field is empty, free among the servers.
    fn suggested_name(&self, cx: &App) -> String {
        let base = if self.form.remote {
            name_from_url(&self.text(URL, cx))
        } else {
            name_from_command(&split_command(&self.text(COMMAND, cx)).unwrap_or_default())
        };
        if base.is_empty() {
            return base;
        }
        let mut name = base.clone();
        let mut suffix = 2usize;
        while self.name_taken(&name) {
            name = format!("{base}-{suffix}");
            suffix += 1;
        }
        name
    }

    fn name_taken(&self, name: &str) -> bool {
        self.settings.active().any(|r| {
            r.server.name == name && self.editing.as_ref().is_none_or(|edited| edited.id != r.id)
        })
    }

    /// Whether the URL is plain HTTP to another device, which anyone on the
    /// network can read or impersonate.
    pub(super) fn sends_clear_text(&self, cx: &App) -> bool {
        let url = self.text(URL, cx);
        // Whether the address is encrypted does not depend on its query.
        let url = url.split_once('?').map_or(url.as_str(), |(base, _)| base);
        validate_api_url(url).is_err() && validate_server_url(url).is_ok()
    }

    /// Whether saving `server` would point the record at another target or
    /// sign-in, which leaves any saved secret behind.
    pub(super) fn retargets(&self, server: &Server) -> bool {
        self.editing
            .as_ref()
            .is_none_or(|old| match (old.server.binding(), server.binding()) {
                (Ok(old), Ok(new)) => old != new,
                _ => true,
            })
    }
}

impl SettingsWindow {
    pub(super) fn gateway_input(
        &self,
        placeholder: &'static str,
        masked: bool,
        cx: &mut Context<Self>,
    ) -> Entity<SearchInput> {
        let input = provider_input(
            move || placeholder.to_owned(),
            "",
            masked,
            &self.config,
            &self.theme,
            cx,
        );
        // `labeled_input` draws the frame.
        input.update(cx, |input, cx| input.set_frameless(cx));
        cx.subscribe(&input, |view, _, _: &Changed, cx| {
            view.gateway.form.error = None;
            view.gateway.form.copied = false;
            view.sync_suggested_name(cx);
            cx.notify();
        })
        .detach();
        input
    }

    pub(in crate::settings_window) fn init_gateway_fields(&mut self, cx: &mut Context<Self>) {
        if !self.gateway.fields.is_empty() {
            return;
        }
        for (label, placeholder, masked) in [
            (fl!("settings-mcp-name"), "", false),
            (fl!("settings-mcp-url"), "https://example.com/mcp", false),
            (
                fl!("settings-mcp-command"),
                "npx -y @playwright/mcp@latest",
                false,
            ),
            (fl!("settings-mcp-agents"), "claude, codex", false),
            (fl!("settings-mcp-tools"), "search, get_issue", false),
            (fl!("settings-mcp-token"), "", true),
            (fl!("settings-mcp-search"), "", false),
            (fl!("settings-mcp-client"), "", false),
            (fl!("settings-mcp-client-secret"), "", true),
            (fl!("settings-mcp-scope"), "read write", false), // i18n: data
            (
                fl!("settings-mcp-authorize-url"),
                "https://example.com/authorize",
                false,
            ),
            (
                fl!("settings-mcp-token-url"),
                "https://example.com/token",
                false,
            ),
            (fl!("settings-mcp-callback-url"), CALLBACK_URL, false),
        ] {
            let input = self.gateway_input(placeholder, masked, cx);
            input.update(cx, |input, cx| input.set_label(&label, cx));
            self.gateway.fields.push(input);
        }
        self.gateway.auth = Auth::Oauth;
        self.gateway.form.remote = true;
    }

    fn sync_suggested_name(&self, cx: &mut Context<Self>) {
        let name = self.gateway.suggested_name(cx);
        if let Some(field) = self.gateway.fields.get(NAME) {
            field.update(cx, |input, cx| input.set_placeholder(&name, cx));
        }
    }

    pub(super) fn add_gateway_secret(&mut self, name: &str, cx: &mut Context<Self>) {
        let key = self.gateway_input("API_KEY", false, cx);
        let value = self.gateway_input("", true, cx);
        key.update(cx, |input, cx| {
            input.set_label(&fl!("settings-mcp-variable-name"), cx);
            input.set_text_quiet(name, cx);
        });
        value.update(cx, |input, cx| {
            input.set_label(&fl!("settings-mcp-variable-value"), cx)
        });
        self.gateway.form.secrets.push((key, value));
        cx.notify();
    }

    pub(super) fn set_gateway_remote(&mut self, remote: bool, cx: &mut Context<Self>) {
        self.gateway.form.remote = remote;
        self.gateway.form.error = None;
        self.sync_suggested_name(cx);
        cx.notify();
    }

    /// Opens the form on `server`: `editing` is the record it would replace.
    pub(in crate::settings_window) fn fill_gateway(
        &mut self,
        editing: Option<Record>,
        server: Server,
        preset: Option<Preset>,
        cx: &mut Context<Self>,
    ) {
        self.init_gateway_fields(cx);
        let join = |items: BTreeSet<String>| items.into_iter().collect::<Vec<_>>().join(", ");
        let remote = server.command.is_none();
        let keys: Vec<(bool, String)> = server
            .secret_headers()
            .map(|name| (false, name.to_owned()))
            .chain(server.params.iter().map(|name| (true, name.clone())))
            .collect();
        let command: Vec<String> = server.command.into_iter().chain(server.args).collect();
        let own_app = server.client_id.is_some() || !server.app.is_empty();
        let advanced = !server.agents.is_empty()
            || !server.tools.is_empty()
            || (own_app && server.auth == Auth::Oauth);
        let app = server.app;
        for (field, value) in [
            (NAME, server.name),
            (URL, server.url.unwrap_or_default()),
            (COMMAND, join_command(&command)),
            (AGENTS, join(server.agents)),
            (TOOLS, join(server.tools)),
            (SECRET, String::new()),
            (CLIENT, server.client_id.unwrap_or_default()),
            (CLIENT_SECRET, String::new()),
            (SCOPE, app.scope.unwrap_or_default()),
            (
                AUTHORIZE_URL,
                app.authorization_endpoint.unwrap_or_default(),
            ),
            (TOKEN_URL, app.token_endpoint.unwrap_or_default()),
            (CALLBACK, app.callback_url.unwrap_or_default()),
        ] {
            if let Some(input) = self.gateway.fields.get(field) {
                input.update(cx, |input, cx| input.set_text_quiet(&value, cx));
            }
        }
        let client_kept = editing.is_some() && app.client_auth != ClientAuth::None;
        self.gateway.editing = editing;
        self.gateway.selected_preset = preset;
        // A command has no sign-in of its own; OAuth is the first choice if
        // the person switches it to a URL.
        self.gateway.auth = if remote { server.auth } else { Auth::Oauth };
        self.gateway.workspace = server.workspace;
        self.gateway.form = Form {
            open: true,
            remote,
            advanced,
            env: server.env,
            client_auth: match app.client_auth {
                ClientAuth::Post => ClientAuth::Post,
                ClientAuth::None | ClientAuth::Basic => ClientAuth::Basic,
            },
            client_kept,
            ..Form::default()
        };
        for name in &server.secret_env {
            self.add_gateway_secret(name, cx);
        }
        for (param, name) in &keys {
            self.add_gateway_key(*param, name, cx);
        }
        // Shows the first empty key, if that is how the server signs in.
        self.set_gateway_auth(self.gateway.auth, cx);
        self.sync_suggested_name(cx);
        cx.notify()
    }

    pub(super) fn open_gateway_form(&mut self, cx: &mut Context<Self>) {
        let server = Server {
            auth: Auth::Oauth,
            ..Server::default()
        };
        self.fill_gateway(None, server, None, cx);
    }

    pub(super) fn close_gateway_form(&mut self, cx: &mut Context<Self>) {
        // Clears the fields too, so no typed secret stays behind.
        self.open_gateway_form(cx);
        self.gateway.form.open = false;
    }

    /// The server the form describes, or what to correct first.
    pub(in crate::settings_window) fn gateway_server(&self, cx: &App) -> Result<Server, String> {
        let state = &self.gateway;
        let form = &state.form;
        let mut server = Server {
            enabled: state.editing.as_ref().is_none_or(|r| r.server.enabled),
            agents: state.list(AGENTS, cx),
            tools: state.list(TOOLS, cx),
            ..Server::default()
        };
        if form.remote {
            let url = state.text(URL, cx);
            if url.is_empty() {
                return Err(fl!("settings-mcp-need-url"));
            }
            if validate_mcp_url(&url).is_err() {
                return Err(fl!("settings-mcp-bad-url"));
            }
            if take_secret_params(&url).is_some() {
                return Err(fl!("settings-mcp-secret-in-url"));
            }
            server.url = Some(url);
            state.read_auth(&mut server, cx)?;
        } else {
            let words = split_command(&state.text(COMMAND, cx))
                .ok_or_else(|| fl!("settings-mcp-bad-quotes"))?;
            let mut words = words.into_iter();
            let command = words
                .next()
                .filter(|command| !command.trim().is_empty())
                .ok_or_else(|| fl!("settings-mcp-need-command"))?;
            server.args = words.collect();
            server.workspace = state.workspace;
            server.env = form.env.clone();
            for (name, value) in &form.secrets {
                let name = name.read(cx).text().trim().to_owned();
                if name.is_empty() && value.read(cx).text().is_empty() {
                    continue;
                }
                if !valid_name(&name)
                    || server.env.contains_key(&name)
                    || server.secret_env.contains(&name)
                {
                    return Err(fl!("settings-mcp-bad-variable"));
                }
                server.secret_env.push(name);
            }
            if !server.secret_env.is_empty() && !Path::new(&command).is_absolute() {
                return Err(Error::SecretCommand.to_string());
            }
            server.command = Some(command);
        }
        server.name = state.text(NAME, cx);
        if server.name.is_empty() {
            server.name = state.suggested_name(cx);
        }
        if !valid_name(&server.name) || server.name.contains("__") || server.name.ends_with('_') {
            return Err(fl!("settings-mcp-bad-name"));
        }
        if state.name_taken(&server.name) {
            return Err(fl!("settings-mcp-name-taken", name = server.name.clone()));
        }
        server.validate().map_err(|error| error.to_string())?;
        Ok(server)
    }

    pub(in crate::settings_window) fn gateway_save(&mut self, cx: &mut Context<Self>) {
        let form = self
            .gateway_server(cx)
            .and_then(|server| Ok((self.gateway.secrets(&server, cx)?, server)));
        let (secrets, server) = match form {
            Ok(form) => form,
            Err(error) => {
                // The field to correct may be among the hidden ones.
                if self.gateway.form.remote && self.gateway.has_own_app(cx) {
                    self.gateway.form.advanced = true;
                }
                self.gateway.form.error = Some(error);
                cx.notify();
                return;
            }
        };
        let connect = server.enabled && (secrets.is_some() || self.gateway.retargets(&server));
        let old = self.gateway.editing.clone();
        let mut next = old.clone().unwrap_or_else(|| Record::new(server.clone()));
        next.server = server;
        self.gateway_task_at(
            Place::Form,
            Task::Save {
                old,
                next: Box::new(next),
                secrets,
                connect,
            },
            cx,
        );
    }
}

/// Splits a command line at spaces outside quotes. Backslashes are plain
/// characters, so Windows paths survive. None if a quote is left open.
pub(in crate::settings_window) fn split_command(line: &str) -> Option<Vec<String>> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quote = None;
    for c in line.chars() {
        match quote {
            Some(open) if c == open => quote = None,
            Some(_) => word.get_or_insert_default().push(c),
            None if matches!(c, '"' | '\'') => {
                quote = Some(c);
                word.get_or_insert_default();
            }
            None if c.is_whitespace() => words.extend(word.take()),
            None => word.get_or_insert_default().push(c),
        }
    }
    words.extend(word);
    quote.is_none().then_some(words)
}

/// The line [`split_command`] splits back into `words`.
pub(in crate::settings_window) fn join_command(words: &[String]) -> String {
    words
        .iter()
        .map(|word| {
            let plain = !word.is_empty()
                && !word
                    .chars()
                    .any(|c| c.is_whitespace() || matches!(c, '"' | '\''));
            if plain {
                word.clone()
            } else if !word.contains('"') {
                format!("\"{word}\"")
            } else {
                format!("'{}'", word.replace('\'', "'\"'\"'"))
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn clean_name(raw: &str) -> String {
    let mut name = String::new();
    for c in raw.chars().take(48) {
        let c = if c.is_ascii_alphanumeric() { c } else { '-' };
        if c != '-' || !(name.is_empty() || name.ends_with('-')) {
            name.push(c.to_ascii_lowercase());
        }
    }
    name.trim_end_matches('-').to_owned()
}

/// `linear` for `https://mcp.linear.app/mcp`, `homeassistant` for
/// `http://192.168.1.4:8123/api/mcp/homeassistant`.
pub(in crate::settings_window) fn name_from_url(raw: &str) -> String {
    let Ok(url) = url::Url::parse(raw) else {
        return String::new();
    };
    let generic = |part: &&str| !matches!(*part, "" | "www" | "mcp" | "api" | "sse" | "v1");
    let named = match url.host() {
        Some(url::Host::Domain(host)) if host != "localhost" => {
            let labels: Vec<_> = host.split('.').collect();
            // The last label is the top-level domain, unless it is the name.
            let names = &labels[..labels.len().saturating_sub(1).max(1)];
            names.iter().copied().find(generic).map(clean_name)
        }
        _ => url.path().split('/').rfind(generic).map(clean_name),
    };
    named
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "server".to_owned())
}

/// `playwright` for `npx -y @playwright/mcp@latest`.
pub(in crate::settings_window) fn name_from_command(words: &[String]) -> String {
    let Some((program, args)) = words.split_first() else {
        return String::new();
    };
    let stem = |path: &str| {
        let file = path.rsplit(['/', '\\']).next().unwrap_or(path);
        file.trim_end_matches(".exe")
            .trim_end_matches(".cmd")
            .to_owned()
    };
    let program = stem(program);
    let runner = matches!(
        program.as_str(),
        "npx" | "bunx" | "uvx" | "pnpm" | "node" | "bun" | "deno" | "python" | "python3"
    );
    let package = args
        .iter()
        .find(|arg| !arg.starts_with('-') && !matches!(arg.as_str(), "dlx" | "run"));
    let Some(package) = package.filter(|_| runner) else {
        return clean_name(&program);
    };
    // Drop a version, but not the `@` that opens a scope.
    let package = match package.rfind('@') {
        Some(at) if at > 0 => &package[..at],
        _ => package.as_str(),
    };
    let base = stem(package);
    let base = base
        .trim_start_matches("mcp-server-")
        .trim_start_matches("server-")
        .trim_start_matches("mcp-")
        .trim_end_matches("-server")
        .trim_end_matches("-mcp");
    let scope = package.strip_prefix('@').and_then(|p| p.split('/').next());
    clean_name(match scope {
        Some(scope) if matches!(base, "" | "mcp" | "server") => scope,
        _ => base,
    })
}
