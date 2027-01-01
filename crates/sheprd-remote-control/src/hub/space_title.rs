//! Names a new worktree's space with the title its agent gives it
//! (`sheprd_chat_protocol::space`), so one a phone made has its name with no
//! desktop open, or before one shows that space.
//!
//! Herdr 1 spaces are named by the chat program itself. Here are those kept
//! in a core's shared document or by Sheprd's own daemon. The rules are the
//! desktop's (`naming/agent_title.rs`): only a linked worktree's space is
//! named, over a name that only stands in or the agent's title it was asked
//! to replace ([`Space::takes`]), and never over one the person gave.

use super::{Event, Hub, core, on_core, sheprd};
use sheprd_chat_protocol::{Change, Space, SpaceTitle, naming::made_up_for};
use sheprd_daemon::client::DaemonClient;
use sheprd_session::{
    NamedBy,
    spaces::{Edit, Spaces, Workspace},
};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::Duration,
};
use tokio::{
    sync::broadcast::error::RecvError,
    time::{Instant, sleep_until},
};

/// How long after a space could not be renamed it is tried again.
const RETRY: Duration = Duration::from_secs(15);
/// The most titles remembered as taken; past it the list starts over.
const MAX_TAKEN: usize = 1024;

/// A title for one space, as a chat gave it.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
struct Offer {
    workspace: String,
    given: SpaceTitle,
}

/// The titles dealt with so far.
#[derive(Default)]
pub(super) struct Titles {
    /// What each chat's title was last tried over, by pane: tried again only
    /// for another title, or once the space is called something else.
    asked: HashMap<String, (Offer, String)>,
    /// When to try again the spaces that could not be renamed.
    pub(super) retry_at: HashMap<String, Instant>,
    /// Each names its space once: two chats naming each other's title would
    /// not end.
    taken: HashSet<Offer>,
}

/// What `workspace` is called now, and whether a title may replace that.
fn standing(workspace: &Workspace) -> Space {
    let title = workspace.label.clone();
    match workspace.named {
        NamedBy::Nobody | NamedBy::Prompt => Space::Unnamed,
        NamedBy::Agent => Space::Titled { title },
        NamedBy::Person if made_up_for(&title, &workspace.cwd) => Space::Unnamed,
        NamedBy::Person => Space::Named { title },
    }
}

/// The edit calling `workspace` what `given` says, when it should be. A name
/// the person gives before the edit lands stays.
fn rename(workspace: &Workspace, given: &SpaceTitle) -> Option<Edit> {
    standing(workspace)
        .takes(given)
        .then(|| Edit::RenameWorkspace {
            id: workspace.id.clone(),
            label: given.title.clone(),
            by: NamedBy::Agent,
            over: Some(workspace.name()),
        })
}

/// Whether `spaces` calls the workspace `id` what `given` says.
fn took(spaces: &Spaces, id: &str, given: &SpaceTitle) -> bool {
    (spaces.workspace(id))
        .is_some_and(|kept| kept.named == NamedBy::Agent && kept.label == given.title)
}

/// Whether `event` may bring a title. A change of the chat's thread reaches
/// subscribers as one of its clients (`chat/continuation.rs`).
fn tells(event: &Event) -> bool {
    match event {
        Event::Reset { .. } => true,
        Event::Change { change, .. } => matches!(**change, Change::Clients { .. }),
        Event::Rail | Event::Connection | Event::Summary => false,
    }
}

impl Hub {
    /// Names spaces as titles arrive, for as long as the hub lives.
    pub(super) async fn follow_space_titles(self: Arc<Self>) {
        let mut steps = self.subscribe_all();
        let mut layout = self.watch_layout();
        let mut titles = Titles::default();
        loop {
            layout.borrow_and_update();
            self.name_spaces(&mut titles).await;
            let retry = titles.retry_at.values().min().copied();
            loop {
                tokio::select! {
                    step = steps.recv() => match step {
                        Ok((_, event)) if !tells(&event) => {}
                        Ok(_) | Err(RecvError::Lagged(_)) => break,
                        Err(RecvError::Closed) => return,
                    },
                    changed = layout.changed() => match changed {
                        Ok(()) => break,
                        Err(_) => return,
                    },
                    () = sleep_until(retry.unwrap_or_else(Instant::now)), if retry.is_some() => break,
                }
            }
        }
    }

    /// Takes every listed chat's title not dealt with yet.
    pub(super) async fn name_spaces(&self, titles: &mut Titles) {
        let now = Instant::now();
        titles.retry_at.retain(|_, at| now < *at);
        let layout = self.layout();
        titles.asked.retain(|pane, _| layout.chat(pane).is_some());
        for workspace in &layout.workspaces {
            let linked = (workspace.worktree.as_ref()).is_some_and(|tree| tree.is_linked_worktree);
            if !linked {
                continue;
            }
            for chat in &workspace.chats {
                if titles.retry_at.contains_key(&workspace.id) {
                    break;
                }
                let given = (self.chat(&chat.pane))
                    .and_then(|chat| chat.space_title())
                    .and_then(|given| given.cleaned());
                let Some(given) = given else {
                    continue;
                };
                let offer = Offer {
                    workspace: workspace.id.clone(),
                    given,
                };
                let asked = (offer.clone(), workspace.label.clone());
                if titles.taken.contains(&offer) || titles.asked.get(&chat.pane) == Some(&asked) {
                    continue;
                }
                match self.title_space(offer.clone()).await {
                    Ok(renamed) => {
                        titles.asked.insert(chat.pane.clone(), asked);
                        if renamed {
                            if titles.taken.len() >= MAX_TAKEN {
                                titles.taken.clear();
                            }
                            titles.taken.insert(offer);
                        }
                    }
                    Err(error) => {
                        tracing::info!(%error, "Cannot give a space its agent's title yet");
                        (titles.retry_at).insert(workspace.id.clone(), Instant::now() + RETRY);
                    }
                }
            }
        }
    }

    /// Calls a space what `offer` says, when its name may be replaced, and
    /// answers whether it was. One kept elsewhere, as by Herdr 1, is left.
    async fn title_space(&self, offer: Offer) -> super::Result<bool> {
        let Offer { workspace, given } = offer;
        if sheprd::is_workspace(&workspace) {
            let Some(id) = sheprd::raw_workspace_id(&workspace) else {
                return Ok(false);
            };
            return on_core(move || title_on_daemon(&sheprd::connect_client(false)?, &id, &given))
                .await;
        }
        let Some(core) = self.core.clone() else {
            return Ok(false);
        };
        on_core(move || core.title_space(&workspace, &given)).await
    }
}

/// [`Hub::title_space`] for the workspace `id` of Sheprd's own daemon.
fn title_on_daemon(client: &DaemonClient, id: &str, given: &SpaceTitle) -> super::Result<bool> {
    let (spaces, _) = client.spaces_get()?;
    let Some(edit) = (spaces.workspace(id)).and_then(|kept| rename(kept, given)) else {
        return Ok(false);
    };
    let (spaces, _) = client.spaces_edit(&[edit])?;
    Ok(took(&spaces, id, given))
}

impl core::Source {
    /// [`Hub::title_space`] for a workspace of the shared document. One
    /// this core does not keep is left without asking the core, which may
    /// not even run beside a Herdr 1.
    fn title_space(&self, workspace: &str, given: &SpaceTitle) -> super::Result<bool> {
        if !self.keeps_workspace(workspace) {
            return Ok(false);
        }
        let mut renamed = false;
        self.change_spaces(|spaces| {
            let edit = (spaces.workspace(workspace)).and_then(|kept| rename(kept, given));
            renamed = edit.is_some();
            edit.map_or(Ok(()), |edit| Ok(spaces.apply(edit)?))
        })?;
        Ok(renamed)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
