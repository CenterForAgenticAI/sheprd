//! Starting a new chat from this window: a tab in the focused workspace, in
//! the focused pane's folder, running the `herdr-acp` that came with this
//! app for the agent the user picked. Once the program reports its pane,
//! discovery attaches the chat view as for any other chat.
//!
//! The endpoint API has no method that starts a command, so this follows the
//! closed-agent reopen: `tab.create` through the connection's script slot,
//! then one fixed line typed into the shell of the pane it made. The
//! program's path rides in the tab's environment rather than in the line,
//! so nothing typed depends on where the app is installed, and the agent's
//! name comes from the shared table, never from daemon text.

use crate::{
    NavigationTarget, SheprdWindow,
    browser::{ClosedHerdrTab, GroupId, Scope, Store},
    i18n::{Localize, fl},
    window::Flash,
};
use gpui::{prelude::*, *};
use serde_json::json;
use sheprd_chat_protocol::{Agent, Settings};
use sheprd_client::Method;
use std::{
    borrow::Cow,
    collections::BTreeMap,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

/// The environment variable the typed line runs the program from.
pub(crate) const PROGRAM_ENV: &str = "HERDR_ACP";
/// Profile managed by the desktop Models page, independent of the
/// environment inherited from a parent shell or another app.
pub(super) const PROFILE_ENV: &str = "SHEPRD_PROVIDER_PROFILE";
pub(super) const PROFILE: &str = "sheprd";

fn profile_assignment(agent: Agent) -> String {
    if agent == Agent::Moltis {
        format!("{PROFILE_ENV}={PROFILE} ")
    } else {
        String::new()
    }
}

pub(super) fn launch_env(
    agent: Agent,
    extra: &BTreeMap<String, String>,
) -> impl Iterator<Item = (&str, &str)> {
    let moltis = agent == Agent::Moltis;
    extra
        .iter()
        .filter(move |(key, _)| !moltis || !key.eq_ignore_ascii_case(PROFILE_ENV))
        .map(|(key, value)| (key.as_str(), value.as_str()))
        .chain(moltis.then_some((PROFILE_ENV, PROFILE)))
}

/// The program's file name on this platform.
const PROGRAM: &str = if cfg!(windows) {
    "herdr-acp.exe"
} else {
    "herdr-acp"
};
pub(crate) use sheprd_client::agent_choice::AgentChoice;

/// Whether `program` takes a brief, from its `--help`: an older one would
/// refuse [`super::brief::FILE_OPTION`] and start nothing. Blocking: run it
/// off the UI thread.
pub(crate) fn takes_briefs(program: &Path) -> bool {
    sheprd_client::agent_choice::offers(program, super::brief::FILE_OPTION)
}

/// Whether `program` starts a finder, asked as [`takes_briefs`] is.
pub(crate) fn takes_finds(program: &Path) -> bool {
    sheprd_client::agent_choice::offers(program, sheprd_chat_protocol::find::FILE_OPTION)
}

mod launch;
mod watch;
#[cfg(test)]
pub(crate) use launch::locate_in;
pub(super) use launch::with_brief_file;
pub(crate) use launch::{
    command_line, locate, remote_command_line, shell_line, shell_words, tab_params,
};
pub(crate) use watch::Launched;

/// The most bytes a line typed into a new pane may hold with its Enter. Until
/// the pane's shell reads keys itself, the terminal keeps the line, and macOS
/// drops what is past 1024 bytes, so the shell would run a cut command.
pub(crate) const MAX_TYPED_LINE: usize = 1024;

/// How long a start may wait for the daemon to make its tab.
const DEADLINE: Duration = Duration::from_secs(15);

#[derive(Debug, thiserror::Error)]
pub enum Error {
    // keep-sorted start
    #[error("{} is not installed on this host", .0.display_name())]
    AgentMissing(Agent),
    /// The brief must first be copied to this host, where the chat runs.
    #[error("the brief is not on the chat's host")]
    BriefHost(sheprd_client::ConnectTarget),
    #[error("this computer's sheprd-acp predates briefs; update Sheprd to start a chat with one")]
    BriefUnsupported,
    #[error("ACP chats are off in Settings")]
    Disabled,
    #[error("this computer's sheprd-acp cannot look for a search; update Sheprd")]
    FindUnsupported,
    #[error("the chat's command cannot be typed into a shell")]
    Line,
    #[error("Enable Lumen in Settings > Labs to start a Lumen chat")]
    LumenDisabled,
    #[error("Sheprd is not connected")]
    NotConnected,
    #[error("this pane has no supported chat route")]
    NotLocal,
    #[error("no workspace is focused")]
    NoWorkspace,
    #[error("the chat it was picked in has closed")]
    PaneClosed,
    #[error("sheprd-acp was not found beside Sheprd or on PATH")]
    ProgramMissing,
    #[error("Sheprd is still looking for sheprd-acp")]
    ProgramUnknown,
    #[error("{0}")]
    Request(#[source] std::sync::Arc<crate::Error>),
    #[error("Herdr's answer did not name the chat's tab")]
    Response,
    #[error("a session can only be resumed on this machine")]
    ResumeRemote,
    #[error("a chat for this session is still starting")]
    ResumeStarting,
    #[error(
        "Another tab operation is in progress. This chat has not started; wait for it to finish, then try again."
    )]
    SlotBusy,
    #[error("Herdr did not open the chat's tab in time")]
    Timeout,
    // keep-sorted end
}

/// Where the `herdr-acp` this window starts chats with is, once looked for.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) enum Program {
    #[default]
    Unknown,
    Looking,
    Found(PathBuf),
    Missing,
}

impl Program {
    /// The program found on this machine. A lookup not yet finished is not
    /// a missing program: it may still find one.
    pub(crate) fn found(&self) -> Result<&Path, Error> {
        match self {
            Self::Found(program) => Ok(program),
            Self::Missing => Err(Error::ProgramMissing),
            Self::Unknown | Self::Looking => Err(Error::ProgramUnknown),
        }
    }
}

/// A chat whose tab is being made, fenced by the selection, connection, and
/// daemon boot it was asked of, like a worktree script.
#[derive(Debug)]
pub(crate) struct Starting {
    agent: Agent,
    /// The settings the chat copies from another, and who asked for it, so a
    /// retry starts the same chat.
    carry: Option<Settings>,
    creator: Option<sheprd_chat_protocol::EndpointId>,
    task: Option<String>,
    /// The brief the chat starts with, whose file its line names.
    brief: Option<super::brief::Brief>,
    /// Return this entry to its original host if the launch line cannot be sent.
    reopen: Option<(Scope, ClosedHerdrTab)>,
    /// The session the chat continues.
    resume: Option<super::resume::Resume>,
    /// Whether the chat runs on an SSH host, so its line finds the host's
    /// own program.
    remote: bool,
    boot: String,
    deadline: Instant,
    selection_epoch: u64,
    generation: u64,
    endpoint_id: String,
    focus: bool,
    request: String,
}

pub(super) enum TabLocation<'a> {
    Beside(Option<&'a str>),
    Workspace(&'a str),
    Checkout { workspace: &'a str, cwd: &'a str },
    Reopen(&'a ClosedHerdrTab),
}

impl SheprdWindow {
    /// Looks for the program once, off the UI thread, and checks whether it
    /// accepts `--choose` and a brief before publishing it so no early start
    /// omits the one or gives the other to a program that refuses it.
    pub(crate) fn locate_chat_program(&mut self, cx: &mut Context<Self>) {
        if self.chats.program != Program::Unknown {
            return;
        }
        self.chats.program = Program::Looking;
        let executor = cx.background_executor().clone();
        let found = executor.spawn(async {
            let program = locate()?;
            let choice = AgentChoice::of(&program);
            let briefs = takes_briefs(&program);
            let finds = takes_finds(&program);
            Some((program, choice, briefs, finds))
        });
        cx.spawn(async move |this, cx| {
            let found = found.await;
            let _ = this.update(cx, |this, cx| {
                match found {
                    Some((program, choice, briefs, finds)) => {
                        this.chats.program = Program::Found(program);
                        this.chats.program_choice = choice;
                        this.chats.program_briefs = briefs;
                        this.chats.program_finds = finds;
                        this.retry_deferred_local_chat_agents(cx);
                    }
                    None => {
                        this.chats.program = Program::Missing;
                        this.chats.agents.clear_deferred_local();
                    }
                }
                this.refresh_landing_chats();
                cx.notify();
            });
        })
        .detach();
    }

    /// Whether this window can start a chat now: the selected Herdr runs on
    /// this machine and the program is here, or it runs on an SSH host,
    /// whose own program the new tab looks for.
    pub(crate) fn can_start_chat(&self) -> bool {
        if !self.config.features.acp_chats {
            return false;
        }
        match self.chat_route() {
            Some(super::Route::Local) => matches!(self.chats.program, Program::Found(_)),
            Some(super::Route::Ssh(_) | super::Route::Remote(_)) => true,
            None => false,
        }
    }

    /// [`Self::can_start_chat`], counting a local program still looked for,
    /// whose start then says so, rather than offering no chat meanwhile.
    pub(crate) fn may_start_chat(&self) -> bool {
        if !self.config.features.acp_chats {
            return false;
        }
        match self.chat_route() {
            Some(super::Route::Local) => self.chats.program != Program::Missing,
            Some(super::Route::Ssh(_) | super::Route::Remote(_)) => true,
            None => false,
        }
    }

    fn chat_endpoint_live(&self, index: usize) -> Option<&crate::state::LiveState> {
        if index == self.selected_endpoint {
            Some(&self.live)
        } else {
            self.endpoints.get(index).map(|endpoint| &endpoint.live)
        }
    }

    pub(crate) fn chat_route(&self) -> Option<super::Route> {
        self.chat_route_for(self.selected_endpoint)
    }

    pub(crate) fn chat_route_for(&self, index: usize) -> Option<super::Route> {
        let endpoint = self.endpoints.get(index)?;
        let live = self.chat_endpoint_live(index)?;
        super::discovery::route(&endpoint.connection.target, live).or_else(|| {
            let host = crate::core_terminals::Host::of(&crate::browser::scope(endpoint));
            self.core_terminals
                .answers(&host)
                .then(|| self.core_chat_route(&host))
                .flatten()
        })
    }

    /// The line that starts a chat with `agent` in a shell Herdr already
    /// opened on the selected host, such as a new worktree's root pane.
    pub(crate) fn chat_line(&self, agent: Agent) -> Result<String, Error> {
        if !self.config.features.acp_chats {
            return Err(Error::Disabled);
        }
        if !self.config.features.chat_agent_enabled(agent) {
            return Err(Error::LumenDisabled);
        }
        if self.chat_agent_missing(agent) {
            return Err(Error::AgentMissing(agent));
        }
        let brief = self.chats.brief.as_ref();
        match self.chat_route().ok_or(Error::NotLocal)? {
            super::Route::Ssh(_) | super::Route::Remote(_) => {
                let line = remote_command_line(agent, brief, self.config.chat.pi_program);
                Ok(match brief {
                    Some(brief) => with_brief_file(&line, brief),
                    None => line,
                })
            }
            super::Route::Local => shell_line(
                agent,
                &self.local_brief_program()?,
                self.chats.program_choice,
                &self.app_chat_env(),
                brief,
            )
            .ok_or(Error::Line),
        }
    }

    /// The environment every chat this window starts carries: the
    /// `[chat.env]` variables with the ones Sheprd sets itself, plus
    /// `carry`, the settings of the chat a new one copies, when they fit
    /// their bound; else the new chat starts with its agent's own.
    pub(crate) fn chat_env(&self, carry: Option<&Settings>) -> Cow<'_, BTreeMap<String, String>> {
        let brief = self.chats.brief.as_ref();
        let mut env = self.app_chat_env();
        if let Some(creator) = &self.chats.creator {
            env.insert(
                sheprd_chat_protocol::EndpointId::CREATOR_ENV.into(),
                creator.to_string(),
            );
            if let Some(thread) = self.chats.thread_of(creator) {
                env.insert(
                    sheprd_chat_protocol::EndpointId::CREATOR_THREAD_ENV.into(),
                    thread.to_string(),
                );
            }
            if let Some(task) = &self.chats.home.task {
                env.insert(
                    sheprd_chat_protocol::EndpointId::TASK_ENV.into(),
                    task.clone(),
                );
            }
        }
        if let Some(brief) = brief {
            if let Some(parent) = &brief.parent
                && let Ok(value) = serde_json::to_string(parent)
            {
                env.insert(
                    sheprd_chat_protocol::ENDPOINT_ENV.to_owned(),
                    brief.endpoint.to_string(),
                );
                env.insert(
                    sheprd_chat_protocol::brief::Delegation::ENV.to_owned(),
                    value,
                );
            }
            env.insert(super::brief::FILE_ENV.to_owned(), brief.program_file());
        }
        match carry.map(Settings::encode).transpose() {
            Ok(Some(text)) => {
                env.insert(sheprd_chat_protocol::SETTINGS_ENV.to_owned(), text);
            }
            Ok(None) => {}
            Err(error) => {
                tracing::warn!(%error, "A new chat starts without the settings it copies");
            }
        }
        Cow::Owned(env)
    }

    /// The `[chat.env]` variables with the ones Sheprd sets itself for
    /// every chat it starts: the pi-family program choice, which
    /// `sheprd-acp` reads as `SHEPRD_PI_PROGRAM`. The window's own chat
    /// launches and the orchestrator's dispatch both carry it.
    pub(crate) fn app_chat_env(&self) -> BTreeMap<String, String> {
        let mut env = self.config.chat.env.clone();
        env.insert(
            sheprd_chat_protocol::PI_PROGRAM_ENV.to_owned(),
            self.config.chat.pi_program.name().to_owned(),
        );
        env
    }

    /// The built-in agent of the chat in pane `key` and the settings it
    /// runs with, for a new chat like it; `None` when no chat this window
    /// shows runs there, or it runs a custom command.
    pub(crate) fn like_chat(&self, key: &str) -> Option<(Agent, Settings)> {
        self.like_chat_on(key, None)
    }

    /// Like [`Self::like_chat`], scoped to `route` when known so a caller on a
    /// background Herdr host finds its own chat without colliding with another
    /// host's pane of the same ID.
    pub(crate) fn like_chat_on(
        &self,
        key: &str,
        route: Option<&super::Route>,
    ) -> Option<(Agent, Settings)> {
        let transcript = self
            .chats
            .launching_chat_on(key, route)?
            .session
            .transcript();
        let agent = Self::home_agent(transcript)?;
        Some((agent, Settings::of(agent, transcript)))
    }

    pub(super) fn home_agent(transcript: &sheprd_chat_protocol::Transcript) -> Option<Agent> {
        transcript
            .harnesses
            .as_ref()
            .and_then(|harnesses| harnesses.current)
            .or_else(|| {
                // Older transcripts without a typed harness use the former
                // display name, which is also the stable wire ID.
                Agent::ALL.iter().copied().find(|agent| {
                    agent.display_name() == transcript.agent
                        || (*agent == Agent::Moltis
                            && transcript.agent.eq_ignore_ascii_case(agent.wire_name()))
                })
            })
    }

    /// This computer's program, refused when a brief starts the chat and it
    /// predates briefs: it would refuse the brief's option and start nothing.
    pub(crate) fn local_brief_program(&self) -> Result<PathBuf, Error> {
        let program = self.chats.program.found()?.to_owned();
        match &self.chats.brief {
            Some(brief) if brief.find && !self.chats.program_finds => Err(Error::FindUnsupported),
            Some(brief) if !brief.find && !self.chats.program_briefs => {
                Err(Error::BriefUnsupported)
            }
            _ => Ok(program),
        }
    }

    pub(crate) fn chat_starting(&self) -> bool {
        self.chats.starting.is_some()
    }

    /// Opens a tab running a chat with `agent` in the workspace of `beside`,
    /// else of the focused pane, in that pane's folder, with the settings
    /// `carry` copies from another chat.
    pub(crate) fn start_chat(
        &mut self,
        agent: Agent,
        beside: Option<&str>,
        carry: Option<&Settings>,
    ) -> Result<(), Error> {
        self.start_chat_with_focus(agent, beside, carry, true)
    }

    pub(crate) fn start_chat_with_focus(
        &mut self,
        agent: Agent,
        beside: Option<&str>,
        carry: Option<&Settings>,
        focus: bool,
    ) -> Result<(), Error> {
        self.start_chat_at(agent, TabLocation::Beside(beside), carry, focus)
    }

    pub(crate) fn start_chat_on_with_focus(
        &mut self,
        endpoint_index: usize,
        agent: Agent,
        beside: Option<&str>,
        carry: Option<&Settings>,
        focus: bool,
    ) -> Result<(), Error> {
        self.start_chat_on(
            endpoint_index,
            agent,
            TabLocation::Beside(beside),
            carry,
            focus,
        )
    }

    pub(crate) fn start_workspace_chat_on(
        &mut self,
        endpoint_index: usize,
        agent: Agent,
        workspace: &str,
        carry: Option<&Settings>,
        focus: bool,
    ) -> Result<(), Error> {
        self.start_chat_on(
            endpoint_index,
            agent,
            TabLocation::Workspace(workspace),
            carry,
            focus,
        )
    }

    /// A workspace menu targets the checkout, not a shell's current directory.
    pub(crate) fn start_checkout_chat(
        &mut self,
        agent: Agent,
        workspace: &str,
        cwd: &str,
    ) -> Result<(), Error> {
        if cwd.trim().is_empty() {
            return Err(Error::NoWorkspace);
        }
        self.start_chat_at(agent, TabLocation::Checkout { workspace, cwd }, None, true)
    }

    pub(super) fn start_chat_at(
        &mut self,
        agent: Agent,
        location: TabLocation<'_>,
        carry: Option<&Settings>,
        focus: bool,
    ) -> Result<(), Error> {
        self.start_chat_on(self.selected_endpoint, agent, location, carry, focus)
    }

    fn start_chat_on(
        &mut self,
        endpoint_index: usize,
        agent: Agent,
        location: TabLocation<'_>,
        carry: Option<&Settings>,
        focus: bool,
    ) -> Result<(), Error> {
        if !self.config.features.acp_chats {
            return Err(Error::Disabled);
        }
        if !self.config.features.chat_agent_enabled(agent) {
            return Err(Error::LumenDisabled);
        }
        if self.chat_agent_missing_on(endpoint_index, agent) {
            return Err(Error::AgentMissing(agent));
        }
        let route = self.chat_route_for(endpoint_index).ok_or(Error::NotLocal)?;
        let target = match route {
            super::Route::Local => sheprd_client::ConnectTarget::Local,
            super::Route::Ssh(_) | super::Route::Remote(_) => self
                .endpoints
                .get(endpoint_index)
                .map(|endpoint| endpoint.connection.target.clone())
                .ok_or(Error::NotConnected)?,
        };
        if let Some(brief) = &self.chats.brief
            && !brief.readable_on(&target)
        {
            return Err(Error::BriefHost(target));
        }
        let program = match route {
            super::Route::Ssh(_) | super::Route::Remote(_) if self.chats.resume.is_some() => {
                return Err(Error::ResumeRemote);
            }
            super::Route::Ssh(_) | super::Route::Remote(_) => None,
            super::Route::Local => Some(self.local_brief_program()?),
        };
        if self.script_slot_busy() {
            return Err(Error::SlotBusy);
        }
        let live = self
            .chat_endpoint_live(endpoint_index)
            .ok_or(Error::NotConnected)?;
        let snapshot = live
            .snapshot
            .as_deref()
            .filter(|_| live.status.is_connected())
            .ok_or(Error::NotConnected)?;
        let (workspace, cwd, reopen) = match location {
            TabLocation::Checkout { workspace, cwd } => (workspace, Some(Cow::Borrowed(cwd)), None),
            TabLocation::Reopen(tab) => (
                tab.workspace_id.as_str(),
                tab.cwd.as_deref().map(Cow::Borrowed),
                Some(tab),
            ),
            TabLocation::Workspace(workspace) => {
                let known = snapshot
                    .workspaces
                    .iter()
                    .find(|candidate| candidate.workspace_id == workspace)
                    .ok_or(Error::NoWorkspace)?;
                let pane = snapshot
                    .panes
                    .iter()
                    .find(|pane| {
                        pane.workspace_id == workspace && pane.tab_id == known.active_tab_id
                    })
                    .or_else(|| {
                        snapshot
                            .panes
                            .iter()
                            .find(|pane| pane.workspace_id == workspace)
                    });
                let cwd = match &self.chats.resume {
                    Some(resume) => Some(resume.cwd.to_string_lossy()),
                    None => pane
                        .and_then(|pane| pane.foreground_cwd.as_deref().or(pane.cwd.as_deref()))
                        .map(Cow::Borrowed),
                };
                (workspace, cwd, None)
            }
            TabLocation::Beside(beside) => {
                let (pane, workspace) = match beside {
                    Some(id) => {
                        let pane = snapshot
                            .panes
                            .iter()
                            .find(|pane| pane.pane_id == id)
                            .ok_or(Error::PaneClosed)?;
                        (Some(pane), pane.workspace_id.as_str())
                    }
                    None => {
                        let pane = snapshot
                            .focused_pane_id
                            .as_deref()
                            .and_then(|id| snapshot.panes.iter().find(|pane| pane.pane_id == id));
                        let workspace = pane
                            .map(|pane| pane.workspace_id.as_str())
                            .or(snapshot.focused_workspace_id.as_deref())
                            .ok_or(Error::NoWorkspace)?;
                        (pane, workspace)
                    }
                };
                // A resumed session runs in its own folder, whatever the pane's.
                let cwd = match &self.chats.resume {
                    Some(resume) => Some(resume.cwd.to_string_lossy()),
                    None => pane
                        .and_then(|pane| pane.foreground_cwd.as_deref().or(pane.cwd.as_deref()))
                        .map(Cow::Borrowed),
                };
                (workspace, cwd, None)
            }
        };
        let boot = snapshot.boot_id.clone();
        let mut params = tab_params(
            workspace,
            cwd.as_deref(),
            agent,
            program.as_deref(),
            &self.chat_env(carry),
            focus,
        );
        if let Some(label) = reopen.and_then(|tab| tab.label.as_deref()) {
            params["label"] = json!(label);
        }
        let endpoint = &self.endpoints[endpoint_index];
        let request = endpoint
            .connection
            .request_script(&boot, Method::TabCreate, params)
            .map_err(|_| Error::NotConnected)?;
        self.chats.last_started = Some(agent);
        self.chats.starting = Some(Starting {
            agent,
            carry: carry.cloned(),
            creator: self.chats.creator.clone(),
            task: self.chats.home.task.clone(),
            brief: self.chats.brief.clone(),
            reopen: reopen.map(|tab| (crate::browser::scope(endpoint), tab.clone())),
            resume: self.chats.resume.clone(),
            remote: program.is_none(),
            boot,
            deadline: Instant::now() + DEADLINE,
            selection_epoch: self.selection_epoch,
            generation: endpoint.generation,
            endpoint_id: endpoint.id.clone(),
            focus,
            request,
        });
        Ok(())
    }

    /// [`Self::start_chat`], reporting a failure as a flash.
    /// Herdr-core chats open in a new tab, like Herdr 1 chats.
    pub(crate) fn start_chat_or_flash(&mut self, agent: Agent, cx: &mut Context<Self>) {
        let started = self.start_chat_here(agent, cx);
        self.report_chat_start(agent, started, cx);
    }

    /// [`Self::start_chat_or_flash`] with `brief` as the chat's first
    /// prompt. A brief no chat will read is deleted off the UI thread.
    pub(crate) fn start_chat_with_brief(
        &mut self,
        agent: Agent,
        brief: super::brief::Brief,
        cx: &mut Context<Self>,
    ) {
        let kept = brief.clone();
        self.chats.brief = Some(brief);
        let started = self.start_chat_here(agent, cx);
        self.chats.brief = None;
        if let Err(error) = started {
            cx.background_executor()
                .spawn(async move { kept.discard() })
                .detach();
            self.flash_chat_error(&error, cx);
        }
        cx.notify();
    }

    fn start_chat_here(&mut self, agent: Agent, cx: &mut Context<Self>) -> Result<(), Error> {
        match self.core_chat_group_tab(None, cx) {
            Some(tab) => self.start_core_chat_in_tab(agent, tab, None, cx),
            None if self.kept_in_front().is_some() => {
                self.start_kept_core_chat(agent, None, None, true, cx)
            }
            None => self.start_chat(agent, None, None),
        }
    }

    /// Starts a chat from a tab strip's launcher, so its tab opens in that
    /// strip's group as one from the strip's "+" does.
    /// Herdr-core chats use the same group ownership as terminal tabs.
    pub(crate) fn start_chat_in(&mut self, agent: Agent, group: GroupId, cx: &mut Context<Self>) {
        let started = if let Some(tab) = self.core_chat_group_tab(Some(group), cx) {
            self.start_core_chat_in_tab(agent, tab, Some(group), cx)
        } else if self.kept_in_front().is_some() {
            self.start_kept_core_chat(agent, None, Some(group), true, cx)
        } else {
            self.start_chat(agent, None, None)
                .map(|()| self.expect_new_tab_in(group))
        };
        self.report_chat_start(agent, started, cx);
    }

    fn report_chat_start(
        &mut self,
        agent: Agent,
        started: Result<(), Error>,
        cx: &mut Context<Self>,
    ) {
        match started {
            Err(error) => self.flash_chat_error(&error, cx),
            // Herdr 1 already shows the pending tab request in the status bar.
            Ok(()) if self.chat_starting() => cx.notify(),
            Ok(()) => self.show_flash(
                Flash::hint(fl!("chat-home-starting", agent = agent.display_name())),
                cx,
            ),
        }
    }

    pub(in crate::chat) fn flash_chat_error(&mut self, error: &Error, cx: &mut Context<Self>) {
        let text = fl!("chat-start-failed", error = error.localize());
        let flash = if matches!(error, Error::SlotBusy) {
            Flash::hint(text)
        } else {
            Flash::warning(text)
        };
        self.show_flash(flash, cx);
    }

    /// Runs every tick: once the tab exists, types the line that starts the
    /// chat and, for an interactive launch, shows its tab.
    pub(super) fn poll_chat_start(&mut self, cx: &mut Context<Self>) {
        let Some(starting) = &self.chats.starting else {
            return;
        };
        let endpoint_index = self
            .endpoints
            .iter()
            .position(|endpoint| endpoint.id == starting.endpoint_id);
        let current = endpoint_index.is_some_and(|index| {
            let focus_ok = !starting.focus
                || (index == self.selected_endpoint
                    && starting.selection_epoch == self.selection_epoch);
            let live = self.chat_endpoint_live(index);
            focus_ok
                && self.endpoints[index].generation == starting.generation
                && live.is_some_and(|live| {
                    live.status.is_connected()
                        && live
                            .snapshot
                            .as_ref()
                            .is_some_and(|snapshot| snapshot.boot_id == starting.boot)
                })
        });
        if !current {
            failed_start(self.chats.starting.take(), cx);
            return self.show_flash(
                Flash::warning(fl!(
                    "chat-start-failed",
                    error = crate::Error::StaleConnection.localize()
                )),
                cx,
            );
        }
        let Some(endpoint_index) = endpoint_index else {
            return;
        };
        if Instant::now() >= starting.deadline {
            failed_start(self.chats.starting.take(), cx);
            return self.show_flash(
                Flash::warning(fl!("chat-start-failed", error = Error::Timeout.localize())),
                cx,
            );
        }
        let request = starting.request.clone();
        let Some(result) =
            self.take_answer_on(endpoint_index, crate::state::Answer::Script, &request)
        else {
            return;
        };
        let Some(starting) = self.chats.starting.take() else {
            return;
        };
        let created = result
            .map_err(|error| super::Error::from(Error::Request(error)).into())
            .and_then(|response| {
                let terminal = crate::worktree_scripts::created_tab_terminal(&response);
                crate::worktree_scripts::created_tab(&response)
                    .map(|(tab, pane)| (tab, pane, terminal))
                    .map_err(|error| match error {
                        crate::Error::WorktreeScripts(crate::worktree_scripts::Error::Response) => {
                            super::Error::from(Error::Response).into()
                        }
                        error => error,
                    })
            });
        let (tab, pane, terminal_id) = match created {
            Ok(created) => created,
            Err(error) => {
                failed_start(Some(starting), cx);
                self.show_flash(
                    Flash::warning(fl!("chat-start-failed", error = error.localize())),
                    cx,
                );
                return;
            }
        };
        let line = if starting.remote {
            remote_command_line(
                starting.agent,
                starting.brief.as_ref(),
                self.config.chat.pi_program,
            )
        } else {
            command_line(
                starting.agent,
                self.chats.program_choice,
                starting.brief.as_ref(),
                starting.resume.as_ref(),
            )
        };
        if line.len() >= MAX_TYPED_LINE {
            tracing::warn!(
                bytes = line.len(),
                "A new chat's line may be cut before its shell reads it"
            );
        }
        if starting.focus {
            match self.type_script_line(&starting.boot, &pane, &line) {
                Ok(()) => {
                    tracing::info!(
                        agent = %starting.agent,
                        %pane,
                        remote = starting.remote,
                        "Typed a new chat's line into its tab"
                    );
                    self.navigate_endpoint(&starting.endpoint_id, NavigationTarget::Tab(&tab), cx);
                    self.watch_chat_start(starting, pane);
                    cx.notify();
                }
                Err(error) => {
                    failed_start(Some(starting), cx);
                    self.show_flash(
                        Flash::warning(fl!("chat-start-failed", error = error.localize())),
                        cx,
                    );
                }
            }
            return;
        }
        // Background tabs (`focus: false`, e.g. `sheprd chat new`) are not
        // viewed by this client, so Herdr drops `ClientShellPaneInput` for
        // them. Deliver the launch line through Herdr's public API instead
        // without stealing focus.
        cx.notify();
        let send = self.send_background_script_line_on(
            endpoint_index,
            &starting.boot,
            &pane,
            terminal_id.as_deref(),
            &line,
            cx,
        );
        let agent = starting.agent;
        let remote = starting.remote;
        cx.spawn(async move |this, cx| match send.await {
            Ok(()) => {
                tracing::info!(
                    %agent,
                    %pane,
                    remote,
                    "Typed a new chat's line into its background tab"
                );
                let _ = this.update(cx, |this, _| this.watch_chat_start(starting, pane));
            }
            Err(error) => {
                tracing::warn!(
                    %agent,
                    %pane,
                    remote,
                    %error,
                    "Failed to type a new chat's line into its background tab"
                );
                let _ = this.update(cx, |this, cx| {
                    this.show_flash(
                        Flash::warning(fl!("chat-start-failed", error = error.localize())),
                        cx,
                    );
                });
                if let Some(brief) = starting.brief {
                    cx.background_executor()
                        .spawn(async move { brief.discard() })
                        .detach();
                }
            }
        })
        .detach();
        cx.notify();
    }
}

/// No launch line went out, so the user can retry immediately, even
/// after switching hosts while the request was in flight.
fn failed_start(starting: Option<Starting>, cx: &mut App) {
    let Some(starting) = starting else {
        return;
    };
    if let Some(resume) = starting.resume {
        resume.release_claim(starting.deadline, cx);
    }
    if let Some((scope, tab)) = starting.reopen {
        Store::update(cx, |store| store.restore_closed_herdr_tab(scope, tab));
    }
    if let Some(brief) = starting.brief {
        cx.background_executor()
            .spawn(async move { brief.discard() })
            .detach();
    }
}
