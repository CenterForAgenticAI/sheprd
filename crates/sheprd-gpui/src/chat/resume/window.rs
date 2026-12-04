//! The `/resume` picker in a window: opening it over a chat's composer,
//! the rows it lists, and starting the chat a row continues.

use std::path::PathBuf;

use gpui::{Context, Task, Window};
use sheprd_chat_protocol::Agent;

use super::{Resumable, Resume, asked, project_folders, resumable, runs};
use crate::{
    SheprdWindow,
    chat::{
        StartError,
        chats::{ChatPane, Menu},
    },
    traces::service::Status,
};

/// What a chat's picker knows of its project.
#[derive(Default)]
pub(crate) struct Picker {
    /// The project's folders once Git answered; `None` while it is asked.
    pub(crate) folders: Option<Vec<PathBuf>>,
    /// The lookup in flight; replacing it drops the old one.
    task: Option<Task<()>>,
}

/// What the picker shows.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Listed {
    /// The project's folders or the traces index are still being read.
    Loading,
    /// The traces index could not be read; why.
    Failed(String),
    Rows(Vec<Resumable>),
}

impl SheprdWindow {
    /// Whether this window can continue a session as a chat: it can start
    /// one, on this computer, whose traces index lists the sessions.
    pub(crate) fn can_resume_chat(&self) -> bool {
        self.can_start_chat() && self.chat_route() == Some(crate::chat::Route::Local)
    }

    /// The folder the pane `pane_id` works in: its chat's session's, else
    /// the pane's own as Herdr reports it.
    pub(crate) fn pane_folder(&self, pane_id: &str) -> Option<PathBuf> {
        self.chats
            .pane(pane_id)
            .and_then(|pane| pane.session.transcript().session.as_ref())
            .and_then(|info| info.cwd.clone())
            .or_else(|| {
                let snapshot = self.live.snapshot.as_ref()?;
                let pane = snapshot.panes.iter().find(|pane| pane.pane_id == pane_id)?;
                pane.foreground_cwd.clone().or_else(|| pane.cwd.clone())
            })
            .map(PathBuf::from)
    }

    /// Opens the picker over the chat on `pane_id`, taking a typed
    /// `/resume` out of its composer, and asks Git for the project's
    /// worktrees off the UI thread.
    pub(in crate::chat) fn open_chat_resume(
        &mut self,
        pane_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(pane) = self.chats.pane_mut(pane_id) else {
            return;
        };
        pane.completion = 0;
        if let Some(input) = pane.composer.clone()
            && (asked(input.read(cx).text()) || super::offered(input.read(cx).text()))
        {
            input.update(cx, |input, cx| input.clear(cx));
        }
        if pane.menu != Some(Menu::Resume) {
            self.toggle_chat_menu(pane_id, Menu::Resume, window, cx);
        }
        let folder = self.pane_folder(pane_id);
        let Some(pane) = self.chats.pane_mut(pane_id) else {
            return;
        };
        let Some(folder) = folder else {
            pane.resume.folders = Some(Vec::new());
            pane.resume.task = None;
            return;
        };
        pane.resume.folders = None;
        let found = cx
            .background_executor()
            .spawn(async move { project_folders(&folder) });
        let key = pane_id.to_owned();
        pane.resume.task = Some(cx.spawn(async move |this, cx| {
            let folders = found.await;
            let _ = this.update(cx, |this, cx| {
                if let Some(pane) = this.chats.pane_mut(&key) {
                    pane.resume.folders = Some(folders);
                    pane.resume.task = None;
                    cx.notify();
                }
            });
        }));
    }

    /// The sessions the picker over `pane` lists, before its search.
    pub(in crate::chat) fn chat_resumable(&self, pane: &ChatPane) -> Listed {
        let Some(folders) = pane.resume.folders.as_ref() else {
            return Listed::Loading;
        };
        match &self.traces.status {
            Status::Starting => Listed::Loading,
            Status::Failed(why) => Listed::Failed(why.clone()),
            Status::Ready(snapshot) => Listed::Rows(resumable(
                &snapshot.sessions,
                snapshot.local_host.as_deref(),
                Some(folders.as_slice()),
            )),
        }
    }

    /// The chat already running `session`, by its pane's key.
    pub(crate) fn chat_running(&self, session: &str) -> Option<String> {
        self.chats
            .panes()
            .find(|pane| runs(pane.session.transcript(), session))
            .map(|pane| pane.target.pane_id.clone())
    }

    /// Takes `row` from the picker over `pane_id`: shows the chat already
    /// running it, else starts one beside this chat.
    pub(in crate::chat) fn pick_chat_resume(
        &mut self,
        pane_id: &str,
        row: Resumable,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .chats
            .pane(pane_id)
            .is_some_and(|pane| pane.menu == Some(Menu::Resume))
        {
            self.toggle_chat_menu(pane_id, Menu::Resume, window, cx);
        }
        if let Some(open) = self.chat_running(&row.session) {
            if open != pane_id {
                self.focus_chat_pane_by_id(&open, cx);
            }
            cx.notify();
            return;
        }
        let resume = Resume {
            session: row.session,
            cwd: PathBuf::from(row.cwd),
        };
        if let Err(error) = self.start_resumed_chat(row.agent, Some(pane_id), resume, true, cx) {
            self.flash_chat_error(&error, cx);
        }
        cx.notify();
    }

    /// Starts a chat with `agent` that continues `resume`, in a new tab
    /// beside the pane `beside`, else the focused one; shown at once when
    /// `focus`, else left in the background, as `sheprd chat new` does.
    pub(crate) fn start_resumed_chat(
        &mut self,
        agent: Agent,
        beside: Option<&str>,
        resume: Resume,
        focus: bool,
        cx: &mut Context<Self>,
    ) -> Result<(), StartError> {
        let core_key = beside.filter(|key| key.starts_with("core:") || key.starts_with("core@"));
        self.chats.resume = Some(resume);
        let started = if let Some(key) = core_key.filter(|_| !focus) {
            self.start_core_chat_beside(agent, key, None, cx)
        } else if let Some(tab) = self.core_chat_group_tab(None, cx) {
            if focus {
                self.start_core_chat_in_tab(agent, tab, None, cx)
            } else {
                self.start_core_chat(agent, tab, None, cx)
            }
        } else if self.kept_in_front().is_some() {
            self.start_kept_core_chat(agent, None, None, focus, cx)
        } else {
            let beside = beside.filter(|_| core_key.is_none());
            self.start_chat_with_focus(agent, beside, None, focus)
        };
        self.chats.resume = None;
        started
    }
}

impl SheprdWindow {
    /// Enter in the picker's search: the first session it lists.
    pub(in crate::chat) fn pick_first_chat_resume(
        &mut self,
        pane_id: &str,
        query: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let row = self
            .chats
            .pane(pane_id)
            .and_then(|pane| match self.chat_resumable(pane) {
                Listed::Rows(rows) => super::matching(&rows, query).next().cloned(),
                Listed::Loading | Listed::Failed(_) => None,
            });
        if let Some(row) = row {
            self.pick_chat_resume(pane_id, row, window, cx);
        }
    }
}

impl SheprdWindow {
    /// The palette's Resume a Chat: the picker over the focused chat, else
    /// a hint that it lists that chat's project.
    pub(crate) fn resume_chat_or_flash(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let focused = self
            .focused_core_key(window, cx)
            .or_else(|| self.live.snapshot.as_ref()?.focused_pane_id.clone())
            .filter(|key| self.chats.pane(key).is_some());
        match focused {
            Some(pane_id) if self.can_resume_chat() => self.open_chat_resume(&pane_id, window, cx),
            Some(_) => self.show_flash(
                crate::window::Flash::hint(crate::i18n::fl!("chat-resume-unavailable")),
                cx,
            ),
            None => self.show_flash(
                crate::window::Flash::hint(crate::i18n::fl!("chat-resume-needs-chat")),
                cx,
            ),
        }
        cx.notify();
    }
}
