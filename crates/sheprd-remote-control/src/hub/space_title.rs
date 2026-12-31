//! Names a new worktree's space with the title its agent gives it
//! (`sheprd_chat_protocol::space`), so one a phone made has its name with no
//! desktop open, or before one shows that space.
//!
//! Herdr 1 spaces are named by the chat program itself. Here are those kept
//! in a core's shared document or by Sheprd's own daemon. The rules are the
//! desktop's (`naming/agent_title.rs`): only a linked worktree's space is
//! named, over a name nobody gave or the agent's title it was asked to
//! replace, and never over one the person gave.

use super::{Event, Hub, core, on_core, sheprd};
use sheprd_chat_protocol::{Change, SpaceTitle, naming::generated_workspace, space};
use sheprd_session::spaces::{Edit, Workspace};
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
struct Titles {
    /// What each chat's title was last tried over, by pane: tried again only
    /// for another title, or once the space is called something else.
    asked: HashMap<String, (Offer, String)>,
    /// When to try again the spaces that could not be renamed.
    retry_at: HashMap<String, Instant>,
    /// Each names its space once: two chats naming each other's title would
    /// not end.
    taken: HashSet<Offer>,
}

/// Whether `given` should name `workspace`.
fn takes(workspace: &Workspace, given: &SpaceTitle) -> bool {
    if !workspace.custom || generated_workspace(&workspace.label) {
        return true;
    }
    workspace.titled
        && workspace.label != given.title
        && given.over.as_ref() == Some(&workspace.label)
}

/// The edit calling `workspace` what `given` says, when it should be.
pub(super) fn rename(workspace: Option<&Workspace>, given: &SpaceTitle) -> Option<Edit> {
    let workspace = workspace.filter(|workspace| takes(workspace, given))?;
    Some(Edit::RenameWorkspace {
        id: workspace.id.clone(),
        label: given.title.clone(),
        titled: true,
    })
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
    async fn name_spaces(&self, titles: &mut Titles) {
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
                let Some(given) = self.chat(&chat.pane).and_then(|chat| chat.space_title()) else {
                    continue;
                };
                let Some(title) = space::title(&given.title) else {
                    continue;
                };
                let offer = Offer {
                    workspace: workspace.id.clone(),
                    given: SpaceTitle { title, ..given },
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
            return on_core(move || sheprd::title_space(&workspace, &given)).await;
        }
        let Some(core) = self.core.clone() else {
            return Ok(false);
        };
        on_core(move || core.title_space(&workspace, &given)).await
    }
}

impl core::Source {
    /// Checked and renamed in one write of the document, so a name the
    /// person gives at the same moment stays.
    fn title_space(&self, workspace: &str, given: &SpaceTitle) -> super::Result<bool> {
        let mut renamed = false;
        self.change_spaces(|spaces| {
            let edit = rename(spaces.workspace(workspace), given);
            renamed = edit.is_some();
            edit.map_or(Ok(()), |edit| Ok(spaces.apply(edit)?))
        })?;
        Ok(renamed)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
