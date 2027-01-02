//! The controller's worker thread: the broker connection (or the embedded
//! broker), access keys, and the person's leases.

use crate::controller::{
    ControllerConfig, Feedback, SharedState, Ticket,
    agent_log::Watch,
    lock,
    machine_ops::{self, CallError, Caller, HUMAN_LEASE_TTL_SECONDS, human_owner},
};
use crate::{
    clock::now_ms,
    model::{BrokerSnapshot, MenuAction, THIS_COMPUTER, http_mcp_config, stdio_mcp_config},
    prefs::{LoginItem, PREFS_NAME, Pref, Prefs},
    viewer::HumanLeases,
};
use sheprd_machine_broker::{
    Backend, BrokerEngine, HttpMcpConfig, HttpMcpHandle, ServerHandle, TokenStore, mcp, server,
    service,
    setup_prompt::{Server, machines},
};
use sheprd_machine_broker_client::{
    Client, paths,
    protocol::{History, LeaseId, MACOS_INSTALL, OnQuit, OwnerKind, Reply, Request},
};
use std::{
    collections::HashMap,
    io::{Read, Write},
    net::{SocketAddr, TcpStream},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, RecvTimeoutError, Sender},
    },
    thread,
    time::Duration,
};

const POLL_INTERVAL: Duration = Duration::from_secs(2);
const DAY_MS: u64 = 24 * 60 * 60 * 1000;

/// What reaches the worker.
pub(super) enum Message {
    Do {
        ticket: Ticket,
        action: MenuAction,
    },
    /// A slow operation ended on its own thread.
    Finished {
        ticket: Ticket,
        outcome: machine_ops::Outcome,
    },
    Refresh,
}

pub(super) struct WorkerRuntime<B: Backend + 'static> {
    pub(super) config: ControllerConfig,
    tokens: Arc<TokenStore>,
    make_backend: Box<dyn Fn() -> B + Send>,
    embedded_engine: Option<Arc<BrokerEngine<B>>>,
    _embedded_socket: Option<ServerHandle>,
    http_mcp: Option<HttpMcpHandle<B>>,
    watching_history: Arc<AtomicBool>,
    watching_log: Arc<Watch>,
    /// Where slow operations report back.
    results: Sender<Message>,
    /// How many of them have not yet.
    under_way: usize,
    human_leases: HashMap<String, LeaseId>,
    published_leases: HumanLeases,
    pub(super) notice: Option<String>,
    pub(super) last_error: Option<String>,
    prefs: Prefs,
}

/// Sheprd holds the LaunchAgent definition locked across a managed restart.
/// A missing definition is normal for the standalone menu bar.
#[cfg(target_os = "macos")]
fn embedding_guard(definition: &std::path::Path) -> std::io::Result<Option<std::fs::File>> {
    match std::fs::File::open(definition) {
        Ok(file) => {
            file.try_lock()?;
            Ok(Some(file))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

impl<B: Backend + 'static> WorkerRuntime<B> {
    pub(super) fn new(
        config: ControllerConfig,
        published_leases: HumanLeases,
        make_backend: Box<dyn Fn() -> B + Send>,
        watching_history: Arc<AtomicBool>,
        watching_log: Arc<Watch>,
        results: Sender<Message>,
    ) -> Self {
        let tokens = Arc::new(TokenStore::new(&config.tokens_path));
        let prefs = Prefs::load(&config.tokens_path.with_file_name(PREFS_NAME));
        if let Some(login) = &config.login
            && let Err(error) = login.follow()
        {
            tracing::warn!(%error, "Cannot update the login item");
        }
        Self {
            config,
            tokens,
            make_backend,
            embedded_engine: None,
            _embedded_socket: None,
            http_mcp: None,
            watching_history,
            watching_log,
            results,
            under_way: 0,
            human_leases: HashMap::new(),
            published_leases,
            notice: None,
            last_error: None,
            prefs,
        }
    }

    /// A file beside the access keys, where the broker keeps its own.
    fn beside(&self, name: &str) -> PathBuf {
        self.config.tokens_path.with_file_name(name)
    }

    fn http_bind(&self) -> SocketAddr {
        self.config
            .mcp_http_bind
            .unwrap_or_else(ControllerConfig::default_http_bind)
    }

    fn ensure_broker(&mut self) {
        if self.embedded_engine.is_some() {
            return;
        }
        if Client::connect(&self.config.socket_path).is_ok() {
            return;
        }
        if !self.config.embed_broker_if_offline {
            return;
        }
        #[cfg(target_os = "macos")]
        let Some(_guard) = service::definition_path()
            .ok()
            .and_then(|path| embedding_guard(&path).ok())
        else {
            // A later refresh retries after the replacement has bound.
            return;
        };
        let engine = Arc::new(BrokerEngine::new((self.make_backend)()));
        // Before anyone can connect, so no agent slips past the person's rules.
        if let Err(error) = engine.keep_settings(self.beside(paths::SETTINGS_NAME)) {
            tracing::warn!(%error, "Agents get the strictest rules until the settings are set again");
        }
        match server::serve_on(&self.config.socket_path, Arc::clone(&engine)) {
            Ok(handle) => {
                tracing::info!(
                    socket = %handle.socket_path().display(),
                    "Started embedded machine broker from menu bar"
                );
                let history = self.beside(paths::HISTORY_NAME);
                if let Err(error) = engine.keep_history(history) {
                    tracing::warn!(%error, "Machine history is off");
                }
                if let Some(folder) = self.config.tokens_path.parent() {
                    engine.keep_agent_log(folder, Arc::clone(&self.tokens));
                }
                self._embedded_socket = Some(handle);
                self.embedded_engine = Some(Arc::clone(&engine));
                if let Some(bind) = self.config.mcp_http_bind
                    && self.prefs.connections
                {
                    self.start_http_mcp(bind);
                }
            }
            Err(error) => {
                self.last_error = Some(format!("could not start broker: {error}"));
            }
        }
    }

    fn start_http_mcp(&mut self, bind: SocketAddr) {
        let Some(engine) = self.embedded_engine.clone() else {
            self.last_error =
                Some("Another program runs the machines, so it decides about connections".into());
            return;
        };
        if self.prefs.keys_left {
            if let Err(error) = self.tokens.revoke_all() {
                // Whoever turned them on is told they are off.
                self.set_pref(Pref::Connections(false));
                self.last_error = Some(format!(
                    "Connections stay off while old keys cannot be removed: {error}"
                ));
                return;
            }
            self.prefs.keys_left = false;
            self.save_prefs();
        }
        let cfg = HttpMcpConfig {
            bind,
            ..HttpMcpConfig::loopback(bind.port())
        };
        match mcp::http::serve_http(cfg, engine, Arc::clone(&self.tokens)) {
            Ok(handle) => {
                tracing::info!(url = %handle.url(), "Agents with a key can connect");
                self.last_error = None;
                self.http_mcp = Some(handle);
            }
            Err(error) => {
                self.last_error = Some(format!("Agents cannot connect: {error}"));
            }
        }
    }

    fn hand_back(
        &mut self,
        name: String,
        expected: Option<LeaseId>,
        note: Option<sheprd_machine_broker_client::protocol::HandoffNote>,
    ) {
        let Some(lease_id) = self
            .human_leases
            .get(&name)
            .filter(|id| expected.as_ref().is_none_or(|expected| expected == *id))
            .cloned()
        else {
            self.last_error = Some("This takeover has ended".into());
            return;
        };
        let suffix = if note.is_some() { " with a note" } else { "" };
        let request = match note {
            Some(note) => Request::HandBackWithNote { lease_id, note },
            None => Request::HandBack { lease_id },
        };
        match self.call_broker(request) {
            Ok(Reply::HandedBack { owner, .. }) => {
                self.human_leases.remove(&name);
                self.notice = Some(format!(
                    "Handed {name} back to {}{suffix}",
                    owner.display_name()
                ));
            }
            Ok(_) => self.last_error = Some("unexpected reply to hand_back".into()),
            Err(error) => self.last_error = Some(error),
        }
    }

    fn caller(&self) -> Caller<B> {
        Caller {
            engine: self.embedded_engine.clone(),
            socket_path: self.config.socket_path.clone(),
        }
    }

    pub(super) fn call_broker(&self, request: Request) -> Result<Reply, String> {
        self.caller().call(request)
    }

    pub(super) fn try_call_broker(&self, request: Request) -> Result<Reply, CallError> {
        self.caller().try_call(request)
    }

    fn refresh(&mut self, shared: &Mutex<SharedState>) {
        self.ensure_broker();

        // Keep any active human takeover leases alive while the menu bar holds them.
        let held: Vec<(String, LeaseId)> = self
            .human_leases
            .iter()
            .map(|(name, id)| (name.clone(), id.clone()))
            .collect();
        for (name, lease_id) in held {
            if self
                .call_broker(Request::Renew {
                    lease_id,
                    ttl_seconds: Some(HUMAN_LEASE_TTL_SECONDS),
                })
                .is_err()
            {
                self.human_leases.remove(&name);
            }
        }

        self.published_leases.publish(&self.human_leases);

        let tokens = self.tokens.list().unwrap_or_default();
        let active_tokens = tokens.iter().filter(|token| !token.revoked).count();
        let mcp_http_url = self.http_mcp.as_ref().map(HttpMcpHandle::url);
        let mcp_http_sessions = self
            .http_mcp
            .as_ref()
            .map_or(0, HttpMcpHandle::active_sessions);

        let mut snapshot = BrokerSnapshot {
            connected: false,
            embedded_broker: self.embedded_engine.is_some(),
            machines_end_with_app: self.config.machines_end_with_app
                && self.embedded_engine.is_some(),
            socket_display: self.config.socket_path.display().to_string(),
            broker_bin_path: self.config.broker_bin_path.clone(),
            mcp_http_url,
            mcp_http_sessions,
            active_tokens,
            tokens,
            human_leases: self.human_leases.keys().cloned().collect(),
            prefs: self.prefs,
            opens_at_login: self.config.login.as_ref().map(LoginItem::is_on),
            broker_service: self.embedded_engine.is_none() && service::is_installed(),
            notice: self.notice.clone(),
            last_error: self.last_error.clone(),
            ..BrokerSnapshot::default()
        };

        match self.call_broker(Request::Status) {
            Ok(Reply::Status {
                machines,
                images,
                capacity,
                install,
            }) => {
                snapshot.connected = true;
                snapshot.install = install;
                snapshot.machines = machines;
                snapshot.images = images;
                snapshot.capacity = Some(capacity);
                if let Ok(Reply::Audit { entries }) = self.call_broker(Request::Audit {
                    since: None,
                    limit: Some(25),
                }) {
                    snapshot.audit = entries;
                }
                if let Ok(Reply::BrokerSettings {
                    settings,
                    problem,
                    recording_problem,
                }) = self.call_broker(Request::Settings)
                {
                    snapshot.settings = Some(settings);
                    snapshot.settings_problem = problem;
                    snapshot.recording_problem = recording_problem;
                }
            }
            Ok(_) => {
                snapshot.last_error = Some("unexpected broker reply".into());
            }
            Err(error) => {
                snapshot.connected = false;
                if snapshot.last_error.is_none() {
                    snapshot.last_error = Some(error);
                }
            }
        }

        let history = (snapshot.connected && self.watching_history.load(Ordering::Relaxed))
            .then(|| self.read_history())
            .flatten();
        let agent_log = self
            .watching_log
            .get()
            .filter(|_| snapshot.connected)
            .map(|view| {
                let before = lock(shared).agent_log.clone();
                Arc::new(self.read_agent_log(view, before.as_deref()))
            });
        let mut shared = lock(shared);
        shared.snapshot = snapshot;
        if agent_log.is_some() {
            shared.agent_log = agent_log;
        }
        if history.is_some() {
            shared.history = history;
        }
    }

    /// The last day of history, which covers today in any time zone. `None`
    /// from a broker too old to keep any.
    fn read_history(&self) -> Option<Arc<History>> {
        let request = Request::History {
            since_ms: Some(now_ms().saturating_sub(DAY_MS)),
            until_ms: None,
            limit: None,
        };
        match self.call_broker(request) {
            Ok(Reply::History { history }) => Some(Arc::new(history)),
            _ => None,
        }
    }

    /// Keeps out agents whose keys still work, as far as this app can, and
    /// says how far that is.
    fn close_door(&mut self) -> &'static str {
        self.last_error = None;
        // Saved, so a restart does not let them in either.
        self.prefs.keys_left = true;
        self.set_pref(Pref::Connections(false));
        if self.embedded_engine.is_none() {
            return "Another program runs the machines, so agents can connect again until you stop it";
        }
        if let Some(handle) = self.http_mcp.take() {
            handle.shutdown();
        }
        if self.last_error.is_none() {
            "Connections are now off"
        } else {
            "Connections are off until Sheprd VM restarts"
        }
    }

    /// Ends every agent's use of the machines, and takes their keys away.
    fn disconnect_everyone(&mut self) {
        // 1. Revoke all bearer tokens so no HTTP client can authenticate.
        let revoked = self.tokens.revoke_all();
        // 2. Immediately preempt all non-human broker leases and waiters
        //    before touching HTTP sessions so long tool calls cannot
        //    delay the kill switch.
        let owner = human_owner();
        let disconnect_result = self.call_broker(Request::EmergencyDisconnect {
            owner,
            reason: Some("triggered from macOS menu bar".into()),
        });
        // 3. Detach all HTTP MCP sessions without blocking on in-flight calls.
        let dropped = self
            .http_mcp
            .as_ref()
            .map_or(0, HttpMcpHandle::disconnect_all);
        let revoked = match revoked {
            Ok(revoked) => revoked,
            Err(error) => {
                tracing::error!(%error, "Cannot revoke the agents' keys");
                let door = self.close_door();
                let ended = match disconnect_result {
                    Ok(Reply::Disconnected { .. }) => "Agents were disconnected".to_owned(),
                    Ok(_) => "Agents may still be connected".to_owned(),
                    Err(other) => format!("Agents may still be connected ({other})"),
                };
                self.last_error = Some(format!(
                    "{ended}, but their keys could not be removed: {error}. {door}"
                ));
                return;
            }
        };
        match disconnect_result {
            Ok(Reply::Disconnected { preempted }) => {
                tracing::info!(
                    machines = preempted.len(),
                    revoked,
                    dropped,
                    "Disconnected all agents"
                );
                self.notice = Some("Every agent is disconnected".into());
            }
            Ok(_) => self.last_error = Some("unexpected disconnect reply".into()),
            Err(error) => self.last_error = Some(error),
        }
    }

    /// Runs `action`, or starts it beside the worker when it is slow. Returns
    /// whether it is done.
    fn execute(&mut self, ticket: Ticket, action: MenuAction, shared: &Mutex<SharedState>) -> bool {
        self.last_error = None;
        self.notice = None;
        match action {
            MenuAction::StartVm(_)
            | MenuAction::SuspendVm(_)
            | MenuAction::StopVm { .. }
            | MenuAction::CreateVm { .. }
            | MenuAction::DeleteVm(_)
            | MenuAction::DuplicateVm { .. }
            | MenuAction::SaveImage { .. }
            | MenuAction::DeleteImage(_) => {
                return self.run_beside(ticket, action);
            }
            MenuAction::RenameVm { name, new_name } => {
                // The broker renames only what nobody drives.
                if let Some(lease_id) = self.human_leases.remove(&name) {
                    let _ = self.call_broker(Request::Release { lease_id });
                }
                let notice = format!("{name} is now {new_name}");
                let request = Request::RenameMachine {
                    owner: human_owner(),
                    machine: name,
                    name: new_name,
                };
                self.simply(request, notice);
            }
            MenuAction::KeepVm(name) => {
                let notice = format!("{name} will be kept");
                let request = Request::KeepMachine {
                    owner: human_owner(),
                    machine: name,
                };
                self.simply(request, notice);
            }
            MenuAction::RenameImage { image, new_name } => {
                let notice = format!("The image {image} is now {new_name}");
                let request = Request::RenameImage {
                    owner: human_owner(),
                    image,
                    name: new_name,
                };
                self.simply(request, notice);
            }
            MenuAction::ConnectAgent(name) => {
                if let Some((name, url, key)) = self.connect_agent(&name) {
                    let server = Server::Address {
                        url: &url,
                        key: &key,
                    };
                    set_clipboard(shared, machines(&server));
                    self.notice = Some(format!("Copied. Paste it into {name}."));
                }
            }
            MenuAction::ConnectApp(name) => {
                if let Some((name, url, key)) = self.connect_agent(&name) {
                    set_clipboard(shared, http_mcp_config(&url, &key));
                    self.notice = Some(format!(
                        "Copied the settings for {name}. Paste them into its MCP settings."
                    ));
                }
            }
            MenuAction::RevokeKey(id) => {
                let name = self
                    .tokens
                    .list()
                    .ok()
                    .and_then(|keys| keys.into_iter().find(|key| key.id == id))
                    .map_or_else(|| "That key".to_owned(), |key| key.label);
                match self.tokens.revoke(&id) {
                    Ok(_) => self.notice = Some(format!("{name} no longer has access")),
                    Err(error) => self.last_error = Some(error.to_string()),
                }
            }
            MenuAction::TakeOverVm(name) => {
                let owner = human_owner();
                match self.call_broker(Request::TakeOver {
                    machine: name.clone(),
                    owner,
                    ttl_seconds: Some(HUMAN_LEASE_TTL_SECONDS),
                    keep_machine: false,
                    keep_driver: true,
                }) {
                    Ok(Reply::Claimed { lease }) => {
                        self.human_leases.insert(name.clone(), lease.lease_id);
                        self.notice = Some(format!("You’re driving {name}"));
                    }
                    Ok(_) => self.last_error = Some("unexpected reply to take_over".into()),
                    Err(error) => self.last_error = Some(error),
                }
            }
            MenuAction::ReleaseHumanLease(name) => {
                if let Some(lease_id) = self.human_leases.remove(&name) {
                    match self.call_broker(Request::Release { lease_id }) {
                        Ok(_) => self.notice = Some(format!("You stopped driving {name}")),
                        Err(error) => self.last_error = Some(error),
                    }
                }
            }
            MenuAction::HandBackVm(name) => self.hand_back(name, None, None),
            MenuAction::ReturnReviewed {
                name,
                lease_id,
                note,
            } => self.hand_back(name, Some(lease_id), note),
            MenuAction::InstallMachine { image, name } => {
                let (owner, name) = (human_owner(), Some(name));
                let request = if image == MACOS_INSTALL {
                    Request::CreateMacos { owner, name }
                } else {
                    Request::CreateLinux {
                        owner,
                        name,
                        image: Some(image),
                    }
                };
                match self.call_broker(request) {
                    // The install row the refresh after this shows is its only
                    // progress message, so nothing stale outlives it.
                    Ok(Reply::Install { install: Some(_) }) => self.notice = None,
                    Ok(_) => self.last_error = Some("unexpected reply to an install".into()),
                    Err(error) => self.last_error = Some(error),
                }
            }
            MenuAction::CancelInstall => {
                match self.call_broker(Request::CancelInstall {
                    owner: human_owner(),
                }) {
                    Ok(Reply::Install { .. }) => self.notice = None,
                    Ok(_) => self.last_error = Some("unexpected reply to cancel_install".into()),
                    Err(error) => self.last_error = Some(error),
                }
            }
            MenuAction::CopySetupPrompt => {
                let server = Server::Program {
                    program: &self.config.broker_bin_path,
                    socket: &self.config.socket_path,
                };
                set_clipboard(shared, machines(&server));
                self.notice = Some(format!(
                    "Copied. Paste it into an agent on {THIS_COMPUTER}."
                ));
            }
            MenuAction::CopyStdioMcpConfig => {
                let socket = self.config.socket_path.to_string_lossy().into_owned();
                let config = stdio_mcp_config(&self.config.broker_bin_path, Some(&socket));
                set_clipboard(shared, config);
                self.notice = Some("Copied. Paste it into the app’s MCP settings.".into());
            }
            MenuAction::CopyLogPrompt => self.copy_log_prompt(shared),
            MenuAction::ConnectLogComputer(host) => self.connect_log_computer(host, shared),
            MenuAction::DisconnectLogComputer(host) => self.disconnect_log_computer(host),
            MenuAction::EmergencyDisconnect => self.disconnect_everyone(),
            MenuAction::ChangeSetting(change) => {
                let request = Request::UpdateSettings {
                    owner: human_owner(),
                    change,
                };
                if let Err(error) = self.call_broker(request) {
                    self.last_error = Some(error);
                }
            }
            MenuAction::SetPref(pref) => {
                self.set_pref(pref);
                match pref {
                    Pref::Connections(true)
                        if self.http_mcp.is_none() && self.embedded_engine.is_some() =>
                    {
                        self.start_http_mcp(self.http_bind());
                    }
                    Pref::Connections(false) => {
                        if let Some(handle) = self.http_mcp.take() {
                            handle.shutdown();
                        }
                    }
                    _ => {}
                }
            }
            MenuAction::OpenAtLogin(on) => {
                if let Some(login) = &self.config.login
                    && let Err(error) = login.set(on)
                {
                    self.last_error = Some(format!("could not change the login item: {error}"));
                }
            }
            MenuAction::RestartBroker => match service::restart() {
                Ok(()) => self.notice = Some("Restarted the background broker".into()),
                Err(error) => self.last_error = Some(error.to_string()),
            },
            // The worker's loop ends on these before they get here.
            MenuAction::Quit | MenuAction::QuitWith { .. } => {}
        }
        true
    }

    fn set_pref(&mut self, pref: Pref) {
        self.prefs = self.prefs.with(pref);
        self.save_prefs();
    }

    fn save_prefs(&mut self) {
        if let Err(error) = self.prefs.save(&self.beside(PREFS_NAME)) {
            self.last_error = Some(format!("could not save that choice: {error}"));
        }
    }

    /// Where the machines end with this process, lets none start any more and
    /// sees those that are starting up, so that all are shut down. Agents may
    /// start them, and reach the broker until it ends.
    fn settle_starts(&self, shared: &Mutex<SharedState>) {
        if !self.config.machines_end_with_app {
            return;
        }
        let Some(engine) = &self.embedded_engine else {
            return;
        };
        if engine.refuse_starts() {
            lock(shared).finishing = true;
            engine.wait_for_starts();
        }
    }

    /// Suspends what quitting should, all at once, and waits for it, or shuts
    /// it down where nothing suspends. A machine that refuses keeps running.
    /// Machines that would lose their power with this process are shut down
    /// whatever was `asked`.
    fn end_before_quitting(&self, shared: &Mutex<SharedState>, asked: Option<bool>) {
        let actions = {
            let mut shared = lock(shared);
            let shut_down = shared.snapshot.machines_end_with_app;
            let wanted = shut_down
                || asked.unwrap_or_else(|| {
                    let settings = shared.snapshot.settings.as_ref();
                    settings.is_some_and(|settings| settings.on_quit == OnQuit::Suspend)
                });
            let machines = shared.snapshot.ended_by_quitting();
            if !wanted || machines.is_empty() {
                return;
            }
            shared.finishing = true;
            machines
                .into_iter()
                .map(|name| {
                    if shared.snapshot.suspends_on_quit(&name) {
                        MenuAction::SuspendVm(name)
                    } else {
                        MenuAction::StopVm { name, force: false }
                    }
                })
                .collect::<Vec<_>>()
        };
        thread::scope(|scope| {
            for action in actions {
                let caller = self.caller();
                scope.spawn(move || {
                    if let Err(error) = machine_ops::run(&caller, None, action) {
                        tracing::warn!(%error, "A machine still ran when quitting");
                    }
                });
            }
        });
    }

    /// Makes a call that only succeeds or fails.
    fn simply(&mut self, request: Request, notice: String) {
        match self.call_broker(request) {
            Ok(_) => self.notice = Some(notice),
            Err(error) => self.last_error = Some(error),
        }
    }

    /// Creates a key for the agent called `name`, opening the connection first
    /// if it is off. Returns its name, the address, and the key.
    fn connect_agent(&mut self, name: &str) -> Option<(String, String, String)> {
        if self.http_mcp.is_none() && self.embedded_engine.is_some() {
            self.start_http_mcp(self.http_bind());
            if self.http_mcp.is_some() {
                self.set_pref(Pref::Connections(true));
            }
        }
        let confirmed_url = if let Some(handle) = self.http_mcp.as_ref() {
            Some(handle.url())
        } else if self.embedded_engine.is_some() {
            // Startup failed above; preserve `self.last_error` without minting a token.
            None
        } else {
            let probe_addr = self.http_bind();
            if probe_http_mcp_health(probe_addr) {
                Some(format!("http://{probe_addr}/mcp"))
            } else {
                self.last_error = Some(format!(
                    "No connection for agents answers at http://{probe_addr}/mcp. Start the broker with --mcp-http {probe_addr}."
                ));
                None
            }
        };
        let url = confirmed_url?;
        match self.tokens.create(name, OwnerKind::Agent) {
            Ok((summary, key)) => Some((summary.label, url, key)),
            Err(error) => {
                self.last_error = Some(error.to_string());
                None
            }
        }
    }

    /// Starts a slow machine operation on a thread of its own, so a machine
    /// that takes a minute to start holds up neither the others nor the
    /// renewal of the person's leases.
    fn run_beside(&mut self, ticket: Ticket, action: MenuAction) -> bool {
        let caller = self.caller();
        let held = action
            .machine()
            .and_then(|name| self.human_leases.get(name))
            .cloned();
        let results = self.results.clone();
        let spawned = thread::Builder::new()
            .name("vm-menubar-machine".into())
            .spawn(move || {
                let outcome = machine_ops::run(&caller, held, action);
                let _ = results.send(Message::Finished { ticket, outcome });
            });
        match spawned {
            Ok(_) => {
                self.under_way += 1;
                false
            }
            Err(error) => {
                self.last_error = Some(error.to_string());
                true
            }
        }
    }

    fn settle(&mut self, outcome: machine_ops::Outcome) {
        self.under_way = self.under_way.saturating_sub(1);
        match outcome {
            Ok(done) => {
                self.last_error = None;
                self.notice = Some(done.notice);
                self.human_leases.extend(done.lease);
            }
            Err(error) => self.last_error = Some(error),
        }
    }
}

pub(super) fn probe_http_mcp_health(addr: SocketAddr) -> bool {
    if !addr.ip().is_loopback() {
        return false;
    }
    const MAX_HEALTH_BYTES: usize = 4096;
    let total_timeout = Duration::from_millis(500);
    let deadline = std::time::Instant::now() + total_timeout;
    let Ok(mut stream) = TcpStream::connect_timeout(&addr, total_timeout) else {
        return false;
    };
    let _ = stream.set_write_timeout(Some(total_timeout));
    let req = format!("GET /health HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n");
    if stream.write_all(req.as_bytes()).is_err() {
        return false;
    }
    let mut response = Vec::with_capacity(256);
    let mut chunk = [0u8; 256];
    while response.len() < MAX_HEALTH_BYTES {
        let remaining = deadline.saturating_duration_since(std::time::Instant::now());
        if remaining.is_zero() {
            break;
        }
        if stream.set_read_timeout(Some(remaining)).is_err() {
            break;
        }
        let need = (MAX_HEALTH_BYTES - response.len()).min(chunk.len());
        match stream.read(&mut chunk[..need]) {
            Ok(0) => break,
            Ok(n) => response.extend_from_slice(&chunk[..n]),
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
    let text = String::from_utf8_lossy(&response);
    text.starts_with("HTTP/1.1 200") && text.contains("\"host_control\":\"impossible\"")
}

pub(super) fn set_clipboard(shared: &Mutex<SharedState>, text: String) {
    lock(shared).pending_clipboard = Some(text);
}

/// Shows an action's result, then lets its button settle.
fn finish<B: Backend + 'static>(
    runtime: &mut WorkerRuntime<B>,
    shared: &Mutex<SharedState>,
    ticket: Ticket,
) {
    runtime.refresh(shared);
    let mut shared = lock(shared);
    let said = match (&runtime.last_error, &runtime.notice) {
        (Some(error), _) => Some((error.clone(), true)),
        (None, Some(notice)) => Some((notice.clone(), false)),
        (None, None) => None,
    };
    if let Some((text, failed)) = said {
        let serial = shared.feedback.as_ref().map_or(0, |last| last.serial) + 1;
        shared.feedback = Some(Feedback {
            serial,
            ticket,
            text,
            failed,
        });
    }
    shared.finished.add(ticket);
    shared.holding.remove(&ticket);
}

pub(super) fn run_worker<B: Backend + 'static>(
    mut runtime: WorkerRuntime<B>,
    shared: &Mutex<SharedState>,
    rx: &Receiver<Message>,
) {
    runtime.refresh(shared);

    let suspend = loop {
        match rx.recv_timeout(POLL_INTERVAL) {
            Ok(Message::Do {
                action: MenuAction::QuitWith { suspend },
                ..
            }) => break Some(suspend),
            Ok(Message::Do {
                action: MenuAction::Quit,
                ..
            }) => break None,
            Err(RecvTimeoutError::Disconnected) => break Some(false),
            Ok(Message::Do { ticket, action }) => {
                if runtime.execute(ticket, action, shared) {
                    finish(&mut runtime, shared, ticket);
                } else {
                    runtime.refresh(shared);
                }
            }
            Ok(Message::Finished { ticket, outcome }) => {
                runtime.settle(outcome);
                finish(&mut runtime, shared, ticket);
            }
            Ok(Message::Refresh) | Err(RecvTimeoutError::Timeout) => runtime.refresh(shared),
        }
    };
    // A machine still starting would run on, unseen by what follows.
    while runtime.under_way > 0 {
        lock(shared).finishing = true;
        match rx.recv_timeout(POLL_INTERVAL) {
            Ok(Message::Finished { ticket, outcome }) => {
                runtime.settle(outcome);
                finish(&mut runtime, shared, ticket);
            }
            Ok(Message::Do { ticket, action }) => {
                if action.runs_while_quitting() {
                    runtime.execute(ticket, action, shared);
                } else if !action.is_quit() {
                    runtime.notice = None;
                    runtime.last_error = Some("Sheprd VM is quitting".into());
                }
                finish(&mut runtime, shared, ticket);
            }
            Ok(Message::Refresh) | Err(RecvTimeoutError::Timeout) => runtime.refresh(shared),
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    runtime.settle_starts(shared);
    // As it is now, which decides what is suspended.
    runtime.refresh(shared);

    // Release any leases held by this menu bar process before exiting.
    let leases: Vec<LeaseId> = runtime.human_leases.drain().map(|(_, id)| id).collect();
    runtime.published_leases.publish(&runtime.human_leases);
    for lease_id in leases {
        let _ = runtime.call_broker(Request::Release { lease_id });
    }
    runtime.end_before_quitting(shared, suspend);
    if let Some(handle) = runtime.http_mcp.take() {
        handle.shutdown();
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use crate::controller::worker::embedding_guard;

    #[test]
    fn managed_restart_prevents_fallback_until_the_replacement_is_ready() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let definition = dir.path().join("broker.plist");
        assert!(embedding_guard(&definition)?.is_none());
        std::fs::write(&definition, b"service")?;
        let restart = std::fs::File::open(&definition)?;
        restart.try_lock()?;
        assert_eq!(
            embedding_guard(&definition).err().map(|err| err.kind()),
            Some(std::io::ErrorKind::WouldBlock)
        );
        drop(restart);
        let fallback = embedding_guard(&definition)?;
        assert!(fallback.is_some());
        assert!(std::fs::File::open(&definition)?.try_lock().is_err());
        Ok(())
    }
}
