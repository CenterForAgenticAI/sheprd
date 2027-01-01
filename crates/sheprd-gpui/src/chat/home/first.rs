//! The first screen of a new install: a prompt, the folder and computer it
//! runs on, and the agent that gets it, across the whole window.
//!
//! It opens at once with what is in memory. Folders, agents and computers
//! are looked for in the background and each shows when it is found; none is
//! waited for, and none replaces what the person picked. A prompt sent before
//! they are known is held and goes as soon as they are.

use crate::{
    SheprdWindow,
    chat::start::Program,
    i18n::fl,
    menu::devices::discover::{self, Known},
    multiline_input::{Changed, MultilineInput},
    state_file,
    worktree_landing::{Landing, Remembered},
};
use gpui::{AppContext as _, Context, Entity, Global, Subscription, Task, Window};
use serde::{Deserialize, Serialize};
use sheprd_chat_protocol::{Agent, MAX_PROMPT_SIZE};
use sheprd_client::ConnectTarget;
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

pub(in crate::chat) mod folders;
mod spaces;
#[cfg(test)]
mod tests;

use folders::{Folder, Places};
pub(super) use spaces::Spaces;

/// How long a prompt sent early waits for its folder and agent.
const HOLD: Duration = Duration::from_secs(45);
/// How often sign-ins are looked at again while no agent has one.
const SIGN_IN_RECHECK: Duration = Duration::from_secs(3);
/// Reports waiting for the window; a search blocks when it falls behind.
const CHANNEL: usize = 8;
const FILE: &str = "first-run.json";
/// Another computer's home folder, wherever that is there.
const HOME: &str = "~";

/// How far a new install has come.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case", tag = "stage")]
pub(crate) enum Stage {
    /// The first screen shows until a prompt is sent or it is left.
    Launch,
    /// The first chat has the window, without a sidebar.
    Chat,
    Done,
}

/// Where this install stands, kept across launches; `None` for one that
/// was used before there was a first screen.
#[derive(Default)]
pub(crate) struct FirstRun {
    stage: Option<Stage>,
    /// Saves one stage after the other, so an earlier one never lands last.
    /// None once the first run is over.
    writer: Option<state_file::Writer<Stage>>,
    /// A window took it: later ones open as usual.
    claimed: bool,
}

impl Global for FirstRun {}

impl FirstRun {
    /// Called before starting GPUI, as it reads the disk.
    pub(crate) fn load() -> Self {
        if crate::instance::is_secondary() {
            return Self::default();
        }
        crate::preferences::state_dir().map_or_else(Self::default, |dir| Self::at(&dir))
    }

    /// The stage kept in the state directory `dir`. Without one, the install
    /// is new only when nothing else was ever saved there. A file that cannot
    /// be read counts as done, so a broken one never hides the window.
    fn at(dir: &Path) -> Self {
        let path = dir.join(FILE);
        let stage = match state_file::read(&path, 4096) {
            Ok(Some(bytes)) => serde_json::from_slice(&bytes).ok(),
            Ok(None) => (!used(dir)).then_some(Stage::Launch),
            Err(error) => {
                tracing::warn!(%error, "Cannot read how far the first run came");
                None
            }
        };
        let writer = match stage {
            Some(Stage::Launch | Stage::Chat) => state_file::Writer::start("first-run", path)
                .inspect_err(|error| tracing::warn!(%error, "Cannot start the first run's writer"))
                .ok(),
            Some(Stage::Done) | None => None,
        };
        Self {
            stage,
            writer,
            claimed: false,
        }
    }

    pub(crate) fn install(self, cx: &mut gpui::App) {
        cx.set_global(self);
        cx.on_app_quit(|cx| {
            let writer = cx.global_mut::<Self>().writer.take();
            cx.background_executor().spawn(async move {
                if let Some(writer) = writer {
                    writer.finish();
                }
            })
        })
        .detach();
    }

    /// The stage, for the first window to ask.
    fn claim(cx: &mut gpui::App) -> Option<Stage> {
        if !cx.has_global::<Self>() {
            return None;
        }
        let first = cx.global_mut::<Self>();
        if std::mem::replace(&mut first.claimed, true) {
            return None;
        }
        first.stage
    }

    /// Keeps `stage`, off the UI thread.
    fn record(stage: Stage, cx: &mut gpui::App) {
        if !cx.has_global::<Self>() {
            return;
        }
        let first = cx.global_mut::<Self>();
        first.stage = Some(stage);
        if let Some(writer) = &first.writer {
            writer.save(stage);
        }
    }
}

/// Whether Sheprd saved anything in `dir` before.
fn used(dir: &Path) -> bool {
    std::fs::read_dir(dir).is_ok_and(|entries| {
        entries
            .flatten()
            .any(|entry| entry.path().extension().is_some_and(|kind| kind == "json"))
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::chat) enum Menu {
    /// How to reach a computer that is not listed.
    Add,
    Agents,
    Computers,
    Folders,
}

/// A computer the prompt can run on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::chat) struct Computer {
    pub(in crate::chat) id: String,
    pub(in crate::chat) target: ConnectTarget,
}

/// What a background search found.
enum Report {
    Computers(Vec<Known>),
    Folders(Vec<Folder>),
    FoldersDone,
    SignedIn(Vec<Agent>),
}

/// A workspace made for a prompt that has not started yet.
struct Made {
    computer: Computer,
    folder: PathBuf,
    workspace: String,
}

pub(in crate::chat) struct Screen {
    pub(in crate::chat) input: Entity<MultilineInput>,
    pub(in crate::chat) computer: Computer,
    /// The folder the prompt runs in, and whether the person picked it.
    pub(in crate::chat) folder: Option<Folder>,
    folder_picked: bool,
    pub(in crate::chat) folders: Vec<Folder>,
    pub(in crate::chat) folders_searching: bool,
    pub(in crate::chat) agent_picked: Option<Agent>,
    /// This computer's agents that hold credentials, once looked at.
    signed_in: Option<Vec<Agent>>,
    signed_in_at: Instant,
    pub(in crate::chat) known: Vec<Known>,
    pub(in crate::chat) menu: Option<Menu>,
    pub(in crate::chat) error: Option<String>,
    /// Since when a sent prompt is held.
    held: Option<Instant>,
    /// The endpoints there were when Add Device opened: a new one is the
    /// computer the person just added, and is picked.
    adding: Option<Vec<String>>,
    made: Option<Made>,
    _reports: Task<()>,
    _typed: Subscription,
}

/// What the screen knows of the agent to use.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::chat) enum Choice {
    /// Still being looked for.
    Looking,
    Agent(Agent),
    /// None is ready; those installed but signed out.
    None(Vec<Agent>),
}

/// The agent a prompt goes to: the one picked, else the preferred one of
/// those ready. `installed` and `signed_in` are `None` until known.
fn choose(
    picked: Option<Agent>,
    installed: Option<&[Agent]>,
    signed_in: Option<&[Agent]>,
    preferred: impl FnOnce(&[Agent]) -> Option<Agent>,
) -> Choice {
    if let Some(agent) = picked {
        return Choice::Agent(agent);
    }
    let Some(installed) = installed else {
        // Credentials are found long before the programs are: show the
        // likely agent meanwhile.
        return signed_in
            .and_then(<[Agent]>::first)
            .map_or(Choice::Looking, |agent| Choice::Agent(*agent));
    };
    let Some(signed_in) = signed_in else {
        return Choice::Looking;
    };
    let ready: Vec<Agent> = installed
        .iter()
        .copied()
        .filter(|agent| signed_in.contains(agent))
        .collect();
    match preferred(&ready).or_else(|| ready.first().copied()) {
        Some(agent) => Choice::Agent(agent),
        None => Choice::None(installed.to_vec()),
    }
}

impl Screen {
    pub(in crate::chat) fn local(&self) -> bool {
        !self.computer.target.is_remote()
    }

    pub(in crate::chat) fn held(&self) -> bool {
        self.held.is_some()
    }

    fn take(&mut self, report: Report) {
        match report {
            Report::Computers(known) => self.known = known,
            Report::Folders(found) => {
                // A pick may have listed one of these already.
                let fresh: Vec<Folder> = found
                    .into_iter()
                    .filter(|folder| !self.folders.contains(folder))
                    .collect();
                self.folders.extend(fresh);
                if self.folder.is_none() && !self.folder_picked && self.local() {
                    self.folder = self.folders.first().cloned();
                }
            }
            Report::FoldersDone => self.folders_searching = false,
            Report::SignedIn(agents) => {
                self.signed_in = Some(agents);
                self.signed_in_at = Instant::now();
            }
        }
    }
}

/// Runs `search` on a thread of its own: each may wait on a program or a
/// slow disk, which must not hold up the others.
fn report(
    name: &str,
    sender: &async_channel::Sender<Report>,
    search: impl FnOnce(async_channel::Sender<Report>) + Send + 'static,
) {
    let sender = sender.clone();
    let spawned = std::thread::Builder::new()
        .name(name.into())
        .spawn(move || search(sender));
    if let Err(error) = spawned {
        tracing::warn!(%error, "Cannot start a first-screen search");
    }
}

fn signed_in() -> Vec<Agent> {
    Agent::ALL
        .iter()
        .copied()
        .filter(|agent| sheprd_client::agent_manage::auth::is_authenticated(*agent))
        .collect()
}

/// Starts every search. Tests feed their own reports instead: these read the
/// real home folder.
fn search(sender: &async_channel::Sender<Report>) {
    if cfg!(test) {
        return;
    }
    report("first-agents", sender, |sender| {
        let _ = sender.send_blocking(Report::SignedIn(signed_in()));
    });
    report("first-folders", sender, |sender| {
        if let Some(places) = Places::here() {
            places.search(|found| sender.send_blocking(Report::Folders(found)).is_ok());
        }
        let _ = sender.send_blocking(Report::FoldersDone);
    });
    report("first-computers", sender, |sender| {
        let Ok(home) = crate::config::home() else {
            return;
        };
        discover::known_computers(folders::unguarded(&home), |known| {
            sender.send_blocking(Report::Computers(known)).is_ok()
        });
    });
}

impl SheprdWindow {
    /// Takes up the first run where it stands, for the first window of a new
    /// install. Called as the window is made, so its first frame is right.
    pub(crate) fn begin_first_run(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.config.features.acp_chats || crate::demo::active() {
            return;
        }
        match FirstRun::claim(cx) {
            Some(Stage::Launch) => {
                // Kept now: from here on other state is saved beside it.
                FirstRun::record(Stage::Launch, cx);
                self.open_first_screen(window, cx);
            }
            Some(Stage::Chat) => self.keep_first_chat(),
            Some(Stage::Done) | None => {}
        }
    }

    pub(in crate::chat) fn open_first_screen(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(endpoint) = self.endpoints.first() else {
            return;
        };
        let computer = Computer {
            id: endpoint.id.clone(),
            target: endpoint.connection.target.clone(),
        };
        let (font, theme) = (self.first_font(), self.theme.clone());
        let input = cx.new(|cx| {
            let mut input = MultilineInput::new(cx);
            input.set_placeholder_with(|| fl!("chat-first-placeholder"), cx);
            input.reset_history(true);
            // Dressed now, so the first frame is not redrawn at another size.
            input.set_appearance(font, theme, cx);
            input
        });
        let focus = input.read(cx).focus.clone();
        window.focus(&focus, cx);
        let typed = cx.subscribe(&input, |this, _, _: &Changed, cx| {
            this.keep_sent_prompt(cx);
            if let Some(screen) = &mut this.chats.home.screen {
                screen.error = None;
                // What goes is what was sent: an edit takes it back.
                screen.held = None;
            }
            cx.notify();
        });
        let (sender, reports) = async_channel::bounded(CHANNEL);
        search(&sender);
        let reports = cx.spawn(async move |this, cx| {
            while let Ok(report) = reports.recv().await {
                let taken = this.update(cx, |this, cx| {
                    let Some(screen) = &mut this.chats.home.screen else {
                        return false;
                    };
                    screen.take(report);
                    cx.notify();
                    true
                });
                if !matches!(taken, Ok(true)) {
                    break;
                }
            }
        });
        self.chats.home.screen = Some(Screen {
            input,
            computer,
            folder: None,
            folder_picked: false,
            folders: Vec::new(),
            folders_searching: true,
            agent_picked: None,
            signed_in: None,
            signed_in_at: Instant::now(),
            known: Vec::new(),
            menu: None,
            error: None,
            held: None,
            adding: None,
            made: None,
            _reports: reports,
            _typed: typed,
        });
        cx.notify();
    }

    fn first_font(&self) -> crate::config::FontConfig {
        crate::config::FontConfig {
            size: self.config.ui.size + 2.,
            ..self.config.ui.clone()
        }
    }

    /// Whether the first screen has the window.
    pub(crate) fn first_screen_open(&self) -> bool {
        self.chats.home.screen.is_some()
    }

    /// Whether the first chat has the window, with no sidebar beside it.
    pub(crate) fn first_chat_alone(&self) -> bool {
        self.chats.home.alone.is_some()
    }

    /// What takes the keyboard in place of the terminals.
    pub(crate) fn first_screen_focus(&self, cx: &gpui::App) -> Option<gpui::FocusHandle> {
        let screen = self.chats.home.screen.as_ref()?;
        Some(screen.input.read(cx).focus.clone())
    }

    fn keep_first_chat(&mut self) {
        self.sidebar_visible = false;
        self.sidebar_start_pending = false;
        self.chats.home.alone = Some(Spaces::default());
    }

    /// The sidebar is wanted from now on.
    pub(crate) fn end_first_chat(&mut self) {
        if self.chats.home.alone.take().is_some() {
            self.chats.home.ended = true;
            self.chats.home.card = true;
        }
    }

    /// Leaves the first screen for the window as it is otherwise. A chat
    /// still starting for its prompt is called off; one that has the prompt
    /// goes on, without taking the window.
    pub(in crate::chat) fn leave_first_screen(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let made = self.chats.home.screen.take().and_then(|screen| screen.made);
        let sent = |job: &super::launch::Job| job.first && job.sent();
        if !self.chats.home.jobs.iter().any(sent) {
            self.chats.home.jobs.retain(|job| !job.first);
            if let Some(made) = made {
                self.close_made(&made, window, cx);
            }
        }
        FirstRun::record(Stage::Done, cx);
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn close_made(&mut self, made: &Made, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(scope) = self.worktree_host_scope(&made.computer.id, &made.computer.target) {
            self.close_kept_workspace_in(&scope, &made.workspace, window, cx);
        }
    }

    /// Puts back the prompt a chat is starting for: what would be typed
    /// over it now would go nowhere.
    fn keep_sent_prompt(&mut self, cx: &mut Context<Self>) {
        let home = &self.chats.home;
        let sent = home.jobs.iter().find(|job| job.first);
        if let Some(prompt) = sent.and_then(super::launch::Job::prompt)
            && let Some(screen) = &home.screen
            && screen.input.read(cx).text() != prompt
        {
            let prompt = prompt.to_owned();
            screen
                .input
                .update(cx, |input, cx| input.set_text_at(&prompt, prompt.len(), cx));
        }
    }

    fn first_index(&self, computer: &Computer) -> Option<usize> {
        self.endpoints.iter().position(|endpoint| {
            endpoint.id == computer.id && endpoint.connection.target == computer.target
        })
    }

    pub(in crate::chat) fn first_choice(&self, screen: &Screen) -> Choice {
        let installed = self
            .first_index(&screen.computer)
            .and_then(|index| self.probed_chat_agents_at(index));
        // Another computer does not say which of its agents are signed in; one
        // that is not asks in its chat.
        let signed_in = if screen.local() {
            screen.signed_in.clone()
        } else {
            installed.clone()
        };
        choose(
            screen.agent_picked,
            installed.as_deref(),
            signed_in.as_deref(),
            |ready| {
                self.suggested_chat_agent(ready, std::time::SystemTime::now())
                    .map(|pick| pick.chosen)
            },
        )
    }

    /// Whether the person may be signing an agent in right now: none of this
    /// computer's can take the prompt, or they are choosing among them.
    fn first_awaits_sign_in(&self, screen: &Screen) -> bool {
        screen.local()
            && screen.signed_in.is_some()
            && (screen.menu == Some(Menu::Agents)
                || !matches!(self.first_choice(screen), Choice::Agent(_)))
    }

    /// The agents ready on the picked computer, for the agent menu.
    pub(in crate::chat) fn first_agents(&self, screen: &Screen) -> Vec<Agent> {
        let mut agents = self
            .first_index(&screen.computer)
            .and_then(|index| self.probed_chat_agents_at(index))
            .unwrap_or_default();
        if screen.local()
            && let Some(signed_in) = &screen.signed_in
        {
            agents.retain(|agent| signed_in.contains(agent));
        }
        agents
    }

    /// The folders to offer on the picked computer.
    pub(in crate::chat) fn first_folders(&self, screen: &Screen) -> Vec<Folder> {
        if screen.local() {
            return screen.folders.clone();
        }
        let Some(index) = self.first_index(&screen.computer) else {
            return Vec::new();
        };
        let mut found: Vec<Folder> = Vec::new();
        for space in self.sessions(index).workspaces() {
            let path = PathBuf::from(&space.cwd);
            if path.parent().is_some() && !found.iter().any(|folder| folder.path == path) {
                found.push(Folder { path, branch: None });
            }
            if found.len() == folders::MAX {
                break;
            }
        }
        // One nothing was opened on yet has no folder to name, once it
        // answered at all.
        if found.is_empty() && self.probed_chat_agents_at(index).is_some() {
            found.push(Folder {
                path: HOME.into(),
                branch: None,
            });
        }
        found
    }

    /// Runs the prompt on the endpoint `id`: its folders and agents replace
    /// those of the computer picked before.
    pub(in crate::chat) fn pick_first_computer(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(endpoint) = self.endpoints.iter().find(|endpoint| endpoint.id == id) else {
            return;
        };
        let computer = Computer {
            id: endpoint.id.clone(),
            target: endpoint.connection.target.clone(),
        };
        let Some(screen) = &mut self.chats.home.screen else {
            return;
        };
        screen.menu = None;
        if screen.computer != computer {
            screen.computer = computer;
            screen.agent_picked = None;
            screen.error = None;
            screen.held = None;
            screen.folder = None;
            screen.folder_picked = false;
        }
        self.settle_first_folder();
        self.probe_chat_agents_for(id, false, cx);
        cx.notify();
    }

    /// Fills in a folder where none is picked, as they become known.
    fn settle_first_folder(&mut self) {
        let Some(screen) = &self.chats.home.screen else {
            return;
        };
        // The home folder only stands in until a better one is known.
        let settled = |folder: &Folder| folder.path != Path::new(HOME);
        if screen.folder.as_ref().is_some_and(settled) || screen.folder_picked {
            return;
        }
        let first = self.first_folders(screen).into_iter().next();
        if let Some(screen) = &mut self.chats.home.screen {
            screen.folder = first;
        }
    }

    pub(in crate::chat) fn pick_first_folder(&mut self, folder: Folder, cx: &mut Context<Self>) {
        if let Some(screen) = &mut self.chats.home.screen {
            if screen.local() && !screen.folders.contains(&folder) {
                screen.folders.insert(0, folder.clone());
            }
            screen.folder = Some(folder);
            screen.folder_picked = true;
            screen.menu = None;
            screen.error = None;
        }
        cx.notify();
    }

    /// Asks for a folder with the system's own picker.
    pub(in crate::chat) fn choose_first_folder(&mut self, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(gpui::PathPromptOptions {
            directories: true,
            files: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = chosen.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let folder = cx
                .background_executor()
                .spawn(async move { Folder::chosen(path) })
                .await;
            let _ = this.update(cx, |this, cx| {
                // The computer may have changed while the picker was open.
                if this.chats.home.screen.as_ref().is_some_and(Screen::local) {
                    this.pick_first_folder(folder, cx);
                }
            });
        })
        .detach();
    }

    /// Opens Add Device, on `target` when one is named; the computer it adds
    /// is picked here.
    pub(in crate::chat) fn add_first_computer(
        &mut self,
        target: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.expect_first_computer();
        match target {
            Some(target) => self.open_device_setup_for(target, window, cx),
            None => self.open_device_setup(window, cx),
        }
        cx.notify();
    }

    /// Looks for another Sheprd over Bluetooth; its relays carry the
    /// connection afterwards.
    pub(in crate::chat) fn add_first_nearby(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.expect_first_computer();
        self.open_nearby_device_setup(window, cx);
        cx.notify();
    }

    /// The next computer saved is the one to run on.
    fn expect_first_computer(&mut self) {
        let before = self.endpoints.iter().map(|ep| ep.id.clone()).collect();
        if let Some(screen) = &mut self.chats.home.screen {
            screen.menu = None;
            screen.adding = Some(before);
        }
    }

    pub(in crate::chat) fn toggle_first_menu(&mut self, menu: Menu, cx: &mut Context<Self>) {
        if let Some(screen) = &mut self.chats.home.screen {
            screen.menu = (screen.menu != Some(menu)).then_some(menu);
        }
        cx.notify();
    }

    /// Sends the prompt, or holds it until what it needs is known.
    pub(in crate::chat) fn send_first_prompt(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(screen) = &mut self.chats.home.screen else {
            return;
        };
        let text = screen.input.read(cx).text();
        if text.trim().is_empty()
            || screen.held()
            || self.chats.home.jobs.iter().any(|job| job.first)
        {
            return;
        }
        screen.menu = None;
        screen.error = None;
        if text.len() > MAX_PROMPT_SIZE {
            screen.error = Some(fl!("chat-prompt-too-long"));
        } else {
            screen.held = Some(Instant::now());
        }
        self.advance_first_prompt(window, cx);
        cx.notify();
    }

    /// Starts the held prompt's chat once its folder, agent and computer are
    /// known. Each tick asks again.
    fn advance_first_prompt(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(screen) = &self.chats.home.screen else {
            return;
        };
        let Some(held) = screen.held else {
            return;
        };
        let late = held.elapsed() >= HOLD;
        let choice = self.first_choice(screen);
        let refused = match (&screen.folder, choice) {
            (None, _) if !(screen.local() && screen.folders_searching) || late => {
                Err(Some(Menu::Folders))
            }
            (_, Choice::None(_)) => Err(None),
            (_, Choice::Looking) if late => Err(Some(Menu::Agents)),
            (None, _) | (_, Choice::Looking) => return,
            (Some(folder), Choice::Agent(agent)) => Ok((folder.path.clone(), agent)),
        };
        let (folder, agent) = match refused {
            Ok(ready) => ready,
            Err(menu) => {
                if let Some(screen) = &mut self.chats.home.screen {
                    screen.held = None;
                    screen.menu = menu;
                }
                cx.notify();
                return;
            }
        };
        // Likely agents show before the installed ones are known; only an
        // installed one is started.
        let local = screen.local();
        let program = matches!(self.chats.program, Program::Found(_) | Program::Missing);
        let installed = self
            .first_index(&screen.computer)
            .and_then(|index| self.probed_chat_agents_at(index));
        if !late && (local && !program || installed.is_none()) {
            return;
        }
        let computer = screen.computer.clone();
        let prompt = screen.input.read(cx).text().to_owned();
        let started = self.start_first_chat(&computer, folder, agent, prompt, window, cx);
        if let Some(screen) = &mut self.chats.home.screen {
            screen.held = None;
            screen.error = started.err();
        }
        cx.notify();
    }

    fn start_first_chat(
        &mut self,
        computer: &Computer,
        folder: PathBuf,
        agent: Agent,
        prompt: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let scope = self
            .worktree_host_scope(&computer.id, &computer.target)
            .ok_or_else(|| fl!("chat-first-offline"))?;
        // The home folder is where a computer starts without one.
        let cwd = (folder != Path::new(HOME)).then(|| folder.clone());
        // A start that failed left its workspace, which this one takes over
        // unless it is for somewhere else.
        let made = self
            .chats
            .home
            .screen
            .as_mut()
            .and_then(|screen| screen.made.take());
        let workspace = match made {
            Some(made) if made.computer == *computer && made.folder == folder => made.workspace,
            made => {
                if let Some(made) = made {
                    self.close_made(&made, window, cx);
                }
                self.keep_workspace_in(&scope, None, cwd.as_deref(), cx)
                    .ok_or_else(|| fl!("chat-first-offline"))?
            }
        };
        if let Some(screen) = &mut self.chats.home.screen {
            screen.made = Some(Made {
                computer: computer.clone(),
                folder: folder.clone(),
                workspace: workspace.clone(),
            });
        }
        self.chats.home.task = Some(super::launch::task(&prompt));
        let started = self.start_core_chat_tab_tracked(
            agent,
            crate::core_terminals::Purpose::Tab {
                focus: false,
                group: None,
                scope,
                workspace: workspace.clone(),
            },
            cwd,
            None,
            cx,
        );
        self.chats.home.task = None;
        let endpoint = started.map_err(|error| error.to_string())?;
        self.chats.home.jobs.push(super::launch::Job::first(
            computer.id.clone(),
            computer.target.clone(),
            agent,
            prompt,
            workspace,
            endpoint,
        ));
        Ok(())
    }

    /// The first chat took its prompt, or never will: the screen gives way
    /// to it, or says why with the prompt still there. Whether the chat takes
    /// the window; not when the person left the screen meanwhile.
    pub(super) fn first_prompt_answered(
        &mut self,
        result: Result<Agent, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let agent = match result {
            Ok(agent) => agent,
            Err(reason) => {
                match &mut self.chats.home.screen {
                    Some(screen) => screen.error = Some(reason),
                    None => self.show_flash(crate::window::Flash::warning(reason), cx),
                }
                return false;
            }
        };
        // "Start another" offers the agent this one went to.
        Remembered::record(Landing::Chat(agent), cx);
        if self.chats.home.screen.take().is_none() {
            return false;
        }
        self.keep_first_chat();
        FirstRun::record(Stage::Chat, cx);
        window.focus(&self.focus, cx);
        true
    }

    /// Runs every tick.
    pub(in crate::chat) fn poll_first_run(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.chats.home.ended) {
            FirstRun::record(Stage::Done, cx);
        }
        if let Some((chat, prompt)) = self.chats.home.unsent.take() {
            self.chats.home.unsent = self
                .keep_unsent_prompt(&chat, prompt, cx)
                .map(|prompt| (chat, prompt));
        }
        if self.first_chat_joined() {
            self.toggle_sidebar();
            cx.notify();
        }
        let font = self.first_font();
        let theme = &self.theme;
        let Some(screen) = &self.chats.home.screen else {
            return;
        };
        let signing_in = self.first_awaits_sign_in(screen);
        let Some(screen) = &mut self.chats.home.screen else {
            return;
        };
        if !screen
            .input
            .read(cx)
            .presentation_matches(&font, theme, None)
        {
            let theme = theme.clone();
            screen
                .input
                .update(cx, |input, cx| input.set_appearance(font, theme, cx));
        }
        let added = screen.adding.as_ref().and_then(|before| {
            self.endpoints
                .iter()
                .find(|endpoint| !before.contains(&endpoint.id))
                .map(|endpoint| endpoint.id.clone())
        });
        let recheck = signing_in && screen.signed_in_at.elapsed() >= SIGN_IN_RECHECK && !cfg!(test);
        let id = screen.computer.id.clone();
        if recheck {
            screen.signed_in_at = Instant::now();
            let look = cx.background_executor().spawn(async { signed_in() });
            cx.spawn(async move |this, cx| {
                let agents = look.await;
                let _ = this.update(cx, |this, cx| {
                    if let Some(screen) = &mut this.chats.home.screen {
                        screen.take(Report::SignedIn(agents));
                        cx.notify();
                    }
                });
            })
            .detach();
        }
        if let Some(added) = added {
            if let Some(screen) = &mut self.chats.home.screen {
                screen.adding = None;
            }
            self.pick_first_computer(&added, cx);
        } else {
            self.probe_chat_agents_for(&id, false, cx);
        }
        self.settle_first_folder();
        self.advance_first_prompt(window, cx);
    }

    /// What a sent prompt is doing.
    pub(in crate::chat) fn first_status(&self) -> Option<String> {
        if let Some(job) = self.chats.home.jobs.iter().find(|job| job.first) {
            return Some(job.status());
        }
        let screen = self
            .chats
            .home
            .screen
            .as_ref()
            .filter(|screen| screen.held())?;
        Some(if screen.folder.is_none() {
            fl!("chat-first-finding-folder")
        } else {
            fl!("chat-first-finding-agent")
        })
    }
}
