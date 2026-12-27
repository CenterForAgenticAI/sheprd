//! MCP gateway preferences. All store, process and network work runs off the UI thread.
mod address;
pub(super) mod auth;
pub(super) mod callback;
pub(super) mod form;
mod phone;
mod render;
mod render_auth;
mod render_form;
mod render_server;

pub(super) use phone::PhoneSignIn;

use super::SettingsWindow;
use crate::{
    cli::control::McpClient, control::protocol::app::McpAction, i18n::fl, search_input::SearchInput,
};
use gpui::{prelude::*, *};
use sheprd_mcp::client::{Error as ClientError, oauth::SecretAddress};
use sheprd_mcp::gateway::review::{Review, Stage};
use sheprd_mcp::gateway::{
    Auth, Config, Error, Preset, Probe, Record, Server, Settings, ToolDetail,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

/// Where the running task's progress or failure shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Place {
    #[default]
    Page,
    Form,
    Row(uuid::Uuid),
}

#[derive(Default)]
pub(super) struct Page {
    pub(super) phone: Option<Review>,
    pub(super) settings: Settings,
    pub(super) signed: Vec<String>,
    /// Servers whose OAuth app has no client secret on this computer yet.
    pub(super) needs_client: BTreeSet<uuid::Uuid>,
    /// Servers that asked for more access than their sign-in has.
    pub(super) needs_access: BTreeSet<uuid::Uuid>,
    /// Servers that would choose where their client secret goes.
    pub(super) needs_address: BTreeSet<uuid::Uuid>,
    /// The address one of them named, waiting for the person's answer.
    pub(super) address: Option<(Record, SecretAddress)>,
    /// The phone whose sign-in waits for that answer.
    pub(super) phone_sign_in: Option<PhoneSignIn>,
    /// The server whose last sign-in found its callback port in use.
    pub(super) busy_port: Option<uuid::Uuid>,
    pub(super) connections: sheprd_mcp::gateway::Connections,
    /// The tools each server last listed, and the server as it was then.
    pub(super) tools: BTreeMap<uuid::Uuid, (Server, Vec<ToolDetail>)>,
    pub(super) npx_available: Option<bool>,
    pub(super) playwright_headless: bool,
    pub(super) selected_preset: Option<Preset>,
    pub(super) fields: Vec<Entity<SearchInput>>,
    pub(super) auth: Auth,
    pub(super) workspace: bool,
    pub(super) editing: Option<Record>,
    pub(super) form: form::Form,
    /// The installed server whose page shows.
    pub(super) open: Option<uuid::Uuid>,
    pub(super) place: Place,
    pub(super) confirm: Option<Record>,
    pub(super) review: Option<(String, McpAction)>,
    pub(super) imports: Vec<Server>,
    pub(super) busy: bool,
    pub(super) status: Option<String>,
    pub(super) error: Option<String>,
    pub(super) cancel: Option<Arc<AtomicBool>>,
}

impl Drop for Page {
    fn drop(&mut self) {
        if let Some(cancel) = &self.cancel {
            cancel.store(true, Ordering::Relaxed)
        }
    }
}

pub(super) enum Task {
    Accept(Review),
    Decline(Review),
    Load,
    Import,
    Sync,
    Put(Option<Record>, Box<Record>),
    /// The form: the record, then its secrets. `connect` signs in or tests
    /// the connection afterwards.
    Save {
        old: Option<Record>,
        next: Box<Record>,
        secrets: Option<auth::Secrets>,
        connect: bool,
    },
    Probe(Record),
    Forget(Record),
    Login(Record),
    /// Finds where the client secret would go, to ask about it.
    Address(Record),
    /// The secret may go to this token endpoint. Connects afterwards.
    Confirm(Record, String),
    Copy(McpClient),
}

struct Loaded {
    phone: Option<Review>,
    settings: Settings,
    signed: Vec<String>,
    needs_client: BTreeSet<uuid::Uuid>,
    needs_access: BTreeSet<uuid::Uuid>,
    needs_address: BTreeSet<uuid::Uuid>,
    address: Option<(Record, SecretAddress)>,
    confirmed: Option<Record>,
    connections: sheprd_mcp::gateway::Connections,
    tools: BTreeMap<uuid::Uuid, Vec<ToolDetail>>,
    npx_available: bool,
    imports: Option<Vec<Server>>,
    store_error: Option<String>,
    probe: Option<(Record, Probe)>,
    copy: Option<String>,
    saved: Option<Saved>,
}

/// A record the form wrote. Its secrets can still have failed.
struct Saved {
    record: Record,
    error: Option<String>,
    connect: bool,
}

fn load(task: Task) -> sheprd_mcp::gateway::Result<Loaded> {
    let c = Config::local()?;
    let mut imports = None;
    let mut probe = None;
    let mut copy = None;
    let mut saved = None;
    let mut address = None;
    let mut confirmed = None;
    match task {
        Task::Load => {}
        Task::Accept(_) => return Err(Error::Invalid),
        Task::Decline(item) => item.decline(&c)?,
        Task::Probe(r) => {
            let found = sheprd_mcp::gateway::probe(&c, &r)?;
            probe = Some((r, found));
        }
        Task::Copy(client) => {
            copy = Some(crate::mcp::setup::gateway(client).ok_or(Error::Invalid)?)
        }
        Task::Import => imports = Some(sheprd_mcp::gateway::candidates()?),
        Task::Sync => c.edit(|s| {
            s.sync = !s.sync;
            Ok(())
        })?,
        Task::Put(old, next) => c.edit(|s| s.put(old.as_ref(), *next))?,
        Task::Forget(r) => c.forget(&r)?,
        Task::Save {
            old,
            next,
            secrets,
            connect,
        } => {
            let record = c.put(old.as_ref(), *next)?;
            let error = secrets
                .and_then(|secrets| secrets.save(&c, &record).err())
                .map(|error| error.to_string());
            saved = Some(Saved {
                record,
                error,
                connect,
            });
        }
        Task::Address(r) => {
            let found = c.find_secret_address(&r)?;
            address = Some((r, found));
        }
        Task::Confirm(r, endpoint) => {
            c.confirm_secret_address(&r, &endpoint)?;
            confirmed = Some(r);
        }
        Task::Login(_) => return Err(Error::Invalid),
    }
    let settings = c.read()?;
    let mut signed = vec![];
    let mut needs_client = BTreeSet::new();
    let mut needs_access = BTreeSet::new();
    let mut needs_address = BTreeSet::new();
    let mut store_error = None;
    for r in settings.active().filter(|r| r.server.requires_secret()) {
        let state = c.signed_in(r).and_then(|signed| {
            Ok((
                signed,
                c.needs_client_secret(r)?,
                c.needs_access(r)?,
                c.needs_secret_address(r)?,
            ))
        });
        match state {
            Ok((is_signed, needs, access, address)) => {
                if is_signed {
                    signed.push(r.server.name.clone());
                }
                if needs {
                    needs_client.insert(r.id);
                }
                if access {
                    needs_access.insert(r.id);
                }
                if address {
                    needs_address.insert(r.id);
                }
            }
            Err(e) => {
                // A locked keyring must not hide the server list or its controls.
                store_error = Some(e.to_string());
                break;
            }
        }
    }
    let (connections, tools) = if settings.active().next().is_some() {
        (
            sheprd_mcp::gateway::connections(&c).unwrap_or_default(),
            // A gateway from an older version only counts them.
            sheprd_mcp::gateway::tools(&c).unwrap_or_default(),
        )
    } else {
        Default::default()
    };
    let npx_available = sheprd_mcp::gateway::command_available("npx");
    Ok(Loaded {
        phone: sheprd_mcp::gateway::review::pending(&c).ok().flatten(),
        connections,
        tools,
        npx_available,
        store_error,
        settings,
        signed,
        needs_client,
        needs_access,
        needs_address,
        address,
        confirmed,
        imports,
        probe,
        copy,
        saved,
    })
}

/// Whether what `old` listed still describes `new`.
fn same_tools(old: &Server, new: &Server) -> bool {
    old.tools == new.tools
        && matches!((old.binding(), new.binding()), (Ok(old), Ok(new)) if old == new)
}

pub(super) fn server_target_summary(server: &Server) -> String {
    if let Some(url) = &server.url {
        return url.clone();
    }
    let Some(command) = &server.command else {
        return String::new();
    };
    if server.args.is_empty() {
        return command.clone();
    }
    let full = format!("{command} {}", server.args.join(" "));
    if full.chars().count() > 96 {
        let truncated: String = full.chars().take(95).collect();
        format!("{truncated}…")
    } else {
        full
    }
}

impl SettingsWindow {
    pub(super) fn open_gateway(&mut self, cx: &mut Context<Self>) {
        self.init_gateway_fields(cx);
        self.gateway_task(Task::Load, cx)
    }

    pub(super) fn review_gateway(
        &mut self,
        name: String,
        action: McpAction,
        cx: &mut Context<Self>,
    ) {
        if self.gateway.fields.is_empty() {
            self.open_gateway(cx)
        }
        self.gateway.review = Some((name, action));
        cx.notify();
    }

    pub(super) fn gateway_preset_record(&self, preset: Preset) -> Option<&Record> {
        self.gateway
            .settings
            .active()
            .find(|r| preset.matches_server(&r.server))
    }

    pub(super) fn gateway_add_preset(
        &mut self,
        preset: Preset,
        headless: bool,
        cx: &mut Context<Self>,
    ) {
        let mut server = preset.to_server();
        if self.gateway.settings.find(&server.name).is_ok() {
            let base = server.name.clone();
            let mut candidate = format!("{base}-mcp");
            let mut suffix = 2usize;
            while self.gateway.settings.find(&candidate).is_ok() {
                candidate = format!("{base}-{suffix}");
                suffix += 1;
            }
            server.name = candidate;
        }
        if headless && !server.args.iter().any(|arg| arg == "--headless") {
            server.args.push("--headless".into());
        }
        self.gateway_task(Task::Put(None, Box::new(Record::new(server))), cx);
    }

    pub(super) fn gateway_toggle_enabled(&mut self, record: Record, cx: &mut Context<Self>) {
        if !self.gateway.settings.trusted(&record) {
            return;
        }
        let mut next = record.clone();
        next.server.enabled = !next.server.enabled;
        self.gateway_task(Task::Put(Some(record), Box::new(next)), cx);
    }

    pub(super) fn gateway_toggle_headless(&mut self, record: Record, cx: &mut Context<Self>) {
        if !self.gateway.settings.trusted(&record) || record.server.command.is_none() {
            return;
        }
        let mut next = record.clone();
        if next.server.args.iter().any(|arg| arg == "--headless") {
            next.server.args.retain(|arg| arg != "--headless");
        } else {
            next.server.args.push("--headless".into());
        }
        self.gateway_task(Task::Put(Some(record), Box::new(next)), cx);
    }

    pub(super) fn gateway_probe(&mut self, record: Record, cx: &mut Context<Self>) {
        self.gateway_task(Task::Probe(record), cx);
    }

    pub(super) fn gateway_request_remove(&mut self, record: Record, cx: &mut Context<Self>) {
        if self.gateway.confirm.as_ref() == Some(&record) {
            let mut deleted = record.clone();
            deleted.deleted = true;
            self.gateway.confirm = None;
            self.gateway_task(Task::Put(Some(record), Box::new(deleted)), cx);
        } else {
            self.gateway.confirm = Some(record);
            cx.notify();
        }
    }

    pub(super) fn gateway_open_in_mcp(
        &mut self,
        record: Record,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_section(super::Section::Mcp, window, cx);
        self.fill_gateway(Some(record.clone()), record.server, None, cx);
    }

    pub(super) fn gateway_task(&mut self, task: Task, cx: &mut Context<Self>) {
        let place = match &task {
            Task::Put(Some(r), _)
            | Task::Probe(r)
            | Task::Forget(r)
            | Task::Login(r)
            | Task::Address(r)
            | Task::Confirm(r, _) => Place::Row(r.id),
            _ => Place::Page,
        };
        self.gateway_task_at(place, task, cx);
    }

    fn gateway_task_at(&mut self, place: Place, task: Task, cx: &mut Context<Self>) {
        if self.gateway.busy || !self.reads_provider_credentials(cx) {
            return;
        }
        let task = self.gateway.ask_first(task);
        self.gateway.address = None;
        // Anything else ends the phone's sign-in along with the question.
        let held = self.gateway.phone_sign_in.take();
        let mut phone = held.filter(|phone| phone.goes_on(&task));
        // A finished sign-in is worth little until the server answers.
        let login = match &task {
            Task::Login(r) => Some(r.id),
            _ => None,
        };
        self.gateway.busy = true;
        self.gateway.busy_port = None;
        self.gateway.place = place;
        self.gateway.form.error = None;
        self.gateway.error = None;
        self.gateway.status = Some(match task {
            Task::Load | Task::Import => fl!("settings-mcp-loading"),
            Task::Probe(_) => fl!("settings-mcp-testing"),
            Task::Login(_) | Task::Address(_) => fl!("settings-mcp-authorizing"),
            _ => fl!("settings-mcp-saving"),
        });
        let cancel = Arc::new(AtomicBool::new(false));
        if matches!(task, Task::Login(_) | Task::Accept(_)) {
            self.gateway.cancel = Some(cancel.clone());
        }
        cx.notify();
        cx.spawn(async move |this, cx| {
            let mut in_browser = false;
            // Set when a sign-in stopped before sending the client secret.
            let mut unconfirmed = None;
            let result = async {
                let task = if let Task::Accept(item) = task {
                    let proposal = item.clone();
                    let outcome = cx
                        .background_executor()
                        .spawn(async move {
                            let c = Config::local()?;
                            proposal.accept(&c)
                        })
                        .await?;
                    if let Some(record) = outcome {
                        phone = Some(PhoneSignIn::new(record.id, item));
                        Task::Login(record)
                    } else {
                        Task::Load
                    }
                } else {
                    task
                };
                if let Task::Login(r) = task {
                    let opened = phone.as_ref().map(PhoneSignIn::browser);
                    let page = callback::return_page(&r);
                    let record = r.clone();
                    let started = cx
                        .background_executor()
                        .spawn(async move {
                            let config = Config::local()?;
                            let pending = config.start_sign_in(&record)?.with_return_page(page);
                            if let Some(opened) = opened {
                                opened();
                            }
                            Ok::<_, Error>((config, pending))
                        })
                        .await;
                    if matches!(started, Err(Error::Client(ClientError::SecretUnconfirmed))) {
                        unconfirmed = Some(r.clone());
                    }
                    let (config, pending) = started?;
                    if cancel.load(Ordering::Relaxed) {
                        return Err(Error::Invalid);
                    }
                    let _ = this.update(cx, |view, cx| {
                        view.gateway.status = Some(fl!("settings-mcp-browser"));
                        cx.notify();
                    });
                    cx.update(|cx| cx.open_url(pending.authorize_url()));
                    let stopped = cancel.clone();
                    let finished = cx
                        .background_executor()
                        .spawn(async move {
                            config.finish_sign_in(&r, pending, || stopped.load(Ordering::Relaxed))
                        })
                        .await;
                    // Whoever cancelled did so in Sheprd, and is there.
                    in_browser = !cancel.load(Ordering::Relaxed);
                    finished?;
                    cx.background_executor()
                        .spawn(async move { load(Task::Load) })
                        .await
                } else {
                    cx.background_executor()
                        .spawn(async move { load(task) })
                        .await
                }
            }
            .await;
            // The person still has to answer, or just did.
            let asking = unconfirmed.is_some()
                || matches!(&result, Ok(data) if data.address.is_some() || data.confirmed.is_some());
            if let Some(phone) = phone.take_if(|_| !asking) {
                let stage = if result.is_ok() {
                    Stage::Completed
                } else {
                    Stage::Failed
                };
                cx.background_executor()
                    .spawn(async move { phone.finish(stage) })
                    .await;
            }
            let shown = this.update(cx, |view, cx| {
                let mut next = None;
                let mut close = false;
                let state = &mut view.gateway;
                state.busy = false;
                state.cancel = None;
                state.status = None;
                state.phone_sign_in = phone;
                match result {
                    Ok(data) => {
                        state.phone = data.phone;
                        state.settings = data.settings;
                        state.npx_available = Some(data.npx_available);
                        state.error = data.store_error;
                        if state.settings.sync && state.settings.member.is_empty() {
                            state.status = Some(fl!("settings-mcp-sync-pending"));
                        }
                        if let Some((record, probe)) = data.probe {
                            state.status = Some(format!(
                                "{} · {}",
                                record.server.name,
                                fl!("settings-mcp-tool-count", count = probe.count)
                            ));
                            if probe.tools.len() == probe.count {
                                state.tools.insert(record.id, (record.server, probe.tools));
                            }
                        }
                        for (id, tools) in data.tools {
                            if let Some(r) = state.settings.active().find(|r| r.id == id) {
                                let server = r.server.clone();
                                state.tools.insert(id, (server, tools));
                            }
                        }
                        state.signed = data.signed;
                        state.needs_client = data.needs_client;
                        state.needs_access = data.needs_access;
                        state.needs_address = data.needs_address;
                        state.address = data.address;
                        next = data.confirmed.map(Self::gateway_connect_task);
                        state.connections = data.connections;
                        if let Some(imports) = data.imports {
                            if imports.is_empty() {
                                state.status = Some(fl!("settings-mcp-no-import"));
                            }
                            state.imports = imports;
                        }
                        if let Some(text) = data.copy {
                            crate::window::clipboard::write::write_item(
                                ClipboardItem::new_string(text),
                                cx,
                            );
                            state.status = Some(fl!("settings-mcp-copied"));
                        }
                        if let Some(saved) = data.saved {
                            if let Some(error) = saved.error {
                                // The record exists now: retrying must
                                // replace it, not add it again.
                                state.editing = Some(saved.record);
                                state.error = Some(error);
                            } else {
                                close = true;
                                state.place = Place::Row(saved.record.id);
                                if saved.connect && state.settings.trusted(&saved.record) {
                                    next = Some(Self::gateway_connect_task(saved.record));
                                }
                            }
                        } else {
                            state.rebase_editing();
                        }
                        if let Some(id) = login {
                            state.needs_access.remove(&id);
                            next = state
                                .settings
                                .active()
                                .find(|r| r.id == id && r.server.enabled)
                                .cloned()
                                .map(Task::Probe);
                        }
                    }
                    Err(_) if unconfirmed.is_some() => {
                        next = unconfirmed.map(Task::Address);
                    }
                    Err(e) => {
                        if let Place::Row(id) = state.place {
                            match &e {
                                Error::MoreAccess => {
                                    state.needs_access.insert(id);
                                }
                                Error::Client(ClientError::CallbackBusy(_)) => {
                                    state.busy_port = Some(id)
                                }
                                _ => {}
                            }
                        }
                        state.error = Some(e.to_string())
                    }
                }
                if close {
                    view.close_gateway_form(cx);
                }
                if let Some(task) = next {
                    view.gateway_task(task, cx);
                }
                cx.notify();
            });
            if in_browser && shown.is_ok() {
                cx.update(callback::bring_forward);
            }
        })
        .detach();
    }
}

impl Page {
    /// Keeps an open form on its record after that record was switched on or
    /// off. Any other change must still fail the save, as it could be
    /// another computer's edit.
    fn rebase_editing(&mut self) {
        let Some(old) = &mut self.editing else { return };
        let Some(now) = self.settings.active().find(|r| r.id == old.id) else {
            return;
        };
        let mut switched = old.server.clone();
        switched.enabled = now.server.enabled;
        if switched == now.server {
            *old = now.clone();
        }
    }
}
