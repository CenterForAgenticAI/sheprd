//! Empty local chats share recent sessions across worktrees. Branch and
//! handoff belong to a particular checkout, even within the same project.

use super::{
    chats::{ChatInput, ChatPane},
    resume::{self, Resumable},
};
use crate::SheprdWindow;
use gpui::Context;
use sheprd_chat_protocol::Status;
use sheprd_memory::{Checkout, Kind, Memory, Scope};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

pub(super) mod first;
mod launch;
#[cfg(test)]
mod tests;

#[derive(Default)]
pub(super) struct Place {
    /// Another project on this computer, in place of the chat's own.
    pub(super) folder: Option<first::folders::Folder>,
    pub(super) host: Option<(String, sheprd_client::ConnectTarget)>,
    /// The workspace a start in another project made. One that failed is
    /// tried again there, not in one more.
    made: Option<(PathBuf, String)>,
    pub(super) worktree: bool,
}

impl Place {
    /// Whether the prompt can run in a new worktree. One is made of the
    /// chat's own project: with another picked, it would quietly go back.
    pub(super) fn takes_worktree(&self) -> bool {
        self.folder.is_none()
    }
}

impl ChatPane {
    pub(super) fn shows_home(&self) -> bool {
        let transcript = self.session.transcript();
        self.session.synced()
            && self.input() == ChatInput::Composer
            && matches!(transcript.status, Status::Starting | Status::Idle)
            && transcript.auth.is_none()
            && transcript.permissions.is_empty()
            && self.session.before_first_prompt()
    }
}

pub(super) struct Project {
    pub(super) common: PathBuf,
    /// The top folder of the checkout the chat is in.
    pub(super) top: PathBuf,
    pub(super) label: String,
    pub(super) branch: Option<String>,
    pub(super) handoff: Option<(i64, String)>,
}

fn project(dir: &Path) -> Option<Project> {
    let checkout = Checkout::find(dir).ok()?;
    let branch = checkout.branch();
    let common = checkout.common_dir;
    let label = crate::memory::io::repo_label(&common, dir);
    let handoff = sheprd_memory::path(&common).and_then(|path| handoff(&path, branch.as_deref()));
    let top = dir.ancestors().find(|dir| dir.join(".git").exists());
    Some(Project {
        top: top.unwrap_or(dir).to_owned(),
        common,
        label,
        branch,
        handoff,
    })
}

fn handoff(path: &Path, branch: Option<&str>) -> Option<(i64, String)> {
    let memory = Memory::open_read_only(path).ok()??;
    memory
        .list(Scope::Here { branch }, sheprd_memory::MAX_LIMIT)
        .ok()?
        .into_iter()
        .filter(|entry| entry.kind == Kind::Handoff)
        .max_by_key(|entry| (entry.branch.is_some(), entry.updated, entry.id))
        .map(|entry| (entry.id, entry.text))
}

#[derive(Default)]
pub(super) struct Cache {
    /// The workspaces each computer had while the first chat has the window.
    alone: Option<first::Spaces>,
    /// The sidebar just came for the first time and says what it is for.
    pub(super) card: bool,
    /// The first chat no longer has the window alone, still to be saved.
    ended: bool,
    /// Recent projects for the folder menu, read again each time it opens.
    /// The last ones show meanwhile.
    pub(super) folders: Option<Vec<first::folders::Folder>>,
    pub(super) folders_reading: bool,
    /// The chats this window just started, by pane.
    pub(super) started: std::collections::HashSet<String>,
    jobs: Vec<launch::Job>,
    /// The first prompt, for the message box of the chat named here: its
    /// agent asked to be signed in before it could be sent.
    unsent: Option<(String, String)>,
    /// The first screen of a new install, while it has the window.
    pub(super) screen: Option<first::Screen>,
    /// The task of the chat being started, which gets it as its first
    /// prompt. Scoped to the synchronous spawn, like `Chats::creator`.
    pub(super) task: Option<String>,
    checkouts: HashMap<PathBuf, Read<Option<Project>>>,
    recent: HashMap<PathBuf, Read<Vec<Resumable>>>,
}

struct Read<T> {
    updated: Option<Instant>,
    value: T,
}

impl<T> Read<T> {
    fn fresh_or_pending(&self) -> bool {
        self.updated
            .is_none_or(|at| at.elapsed() < Duration::from_secs(60))
    }
}

// Keep the previous answer while refreshing. In-flight keys cannot be
// evicted, so a late answer never replaces a newer one.
fn begin<T: Default>(cache: &mut HashMap<PathBuf, Read<T>>, key: &Path) -> bool {
    if let Some(read) = cache.get_mut(key) {
        if read.fresh_or_pending() {
            return false;
        }
        read.updated = None;
    } else {
        if cache.len() >= 16 {
            let oldest = cache
                .iter()
                .filter_map(|(path, read)| Some((read.updated?, path)))
                .min();
            let Some((_, path)) = oldest else {
                return false;
            };
            cache.remove(&path.clone());
        }
        cache.insert(
            key.to_owned(),
            Read {
                updated: None,
                value: T::default(),
            },
        );
    }
    true
}

impl SheprdWindow {
    pub(in crate::chat) fn home_project(&self, chat: &ChatPane) -> Option<&Project> {
        if !chat.target.is_local() {
            return None;
        }
        let dir = self.pane_folder(&chat.target.pane_id)?;
        self.chats.home.checkouts.get(&dir)?.value.as_ref()
    }

    /// Whether `path` is where the chat already works: its folder, or the top
    /// of its checkout. A repository around that one is another project.
    pub(in crate::chat) fn works_in(&self, chat: &ChatPane, path: &Path) -> bool {
        self.pane_folder(&chat.target.pane_id)
            .is_some_and(|dir| dir == path)
            || self
                .home_project(chat)
                .is_some_and(|project| project.top == path)
    }

    pub(in crate::chat) fn home_recent(&self, project: &Project) -> &[Resumable] {
        self.chats
            .home
            .recent
            .get(&project.common)
            .map_or(&[], |read| &read.value)
    }

    /// Lets a new chat of a repository choose where its first prompt runs.
    fn offer_home_place(&mut self, pane_id: &str) {
        let offers = self.chats.pane(pane_id).is_some_and(|pane| {
            pane.place.is_none()
                && pane.target.existing.is_none()
                && self.home_workspace(pane).is_some()
        });
        if offers && let Some(pane) = self.chats.pane_mut(pane_id) {
            pane.place = Some(Place::default());
        }
    }

    pub(crate) fn poll_chat_home(&mut self, pane_id: &str, cx: &mut Context<Self>) {
        if !self
            .chats
            .pane(pane_id)
            .is_some_and(|pane| pane.target.is_local() && pane.shows_home())
        {
            return;
        }
        self.offer_home_place(pane_id);
        let Some(dir) = self.pane_folder(pane_id) else {
            return;
        };
        if begin(&mut self.chats.home.checkouts, &dir) {
            let folder = dir.clone();
            let load = cx
                .background_executor()
                .spawn(async move { project(&folder) });
            cx.spawn(async move |this, cx| {
                let value = load.await;
                let _ = this.update(cx, |this, cx| {
                    this.chats.home.checkouts.insert(
                        dir,
                        Read {
                            updated: Some(Instant::now()),
                            value,
                        },
                    );
                    cx.notify();
                });
            })
            .detach();
            return;
        }
        let Some(repo) = self
            .chats
            .home
            .checkouts
            .get(&dir)
            .and_then(|read| read.value.as_ref())
        else {
            return;
        };
        if self
            .chats
            .home
            .recent
            .get(&repo.common)
            .is_some_and(Read::fresh_or_pending)
            || !self.can_resume_chat()
        {
            return;
        }
        let common = repo.common.clone();
        let Some(pool) = resume::traces_pool(cx) else {
            return;
        };
        if !begin(&mut self.chats.home.recent, &common) {
            return;
        }
        let load = cx.background_executor().spawn(async move {
            let mut rows = resume::lookup(&pool, &resume::Scope::Project(dir)).unwrap_or_default();
            rows.retain(|row| row.messages > 0);
            rows.truncate(4); // Three rows and room to skip this chat.
            rows
        });
        cx.spawn(async move |this, cx| {
            let value = load.await;
            let _ = this.update(cx, |this, cx| {
                this.chats.home.recent.insert(
                    common,
                    Read {
                        updated: Some(Instant::now()),
                        value,
                    },
                );
                cx.notify();
            });
        })
        .detach();
    }
}
