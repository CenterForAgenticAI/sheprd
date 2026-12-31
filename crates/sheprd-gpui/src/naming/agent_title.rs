//! Names a worktree's space with the title its agent gives it
//! (`sheprd_chat_protocol::space`), and tells each chat what its space is
//! called now, so the agent gives another only when that no longer fits.
//!
//! Only a name Sheprd gave is replaced: one made up for the worktree, taken
//! from the first prompt, or given by an agent. After a restart, the names
//! agents gave are read back ([`super::known`]), and the chats' first
//! prompts tell the rest. For a name the person gave, the title is
//! offered in the chat instead (`chat/view/space_offer.rs`), until they
//! refuse one. A main checkout's name always stays.

use super::{
    auto_rename::{AutoRenameClaims, SpaceKey},
    known::{KnownNames, KnownSpace, List},
};
use crate::{SheprdWindow, browser::Store, chat::first_prompt_label, i18n::Localize};
use gpui::{App, Context};
use sheprd_chat_protocol::{Space, SpaceTitle, naming::generated_workspace, space};
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

/// The most titles taken for one space while the app runs.
const MAX_TITLES: usize = 64;
/// How long after a space could not be renamed it is tried again.
const RETRY: Duration = Duration::from_secs(5);

/// What was last read of a chat to tell who named its space: the name, and
/// whether it had a prompt.
type Read = (String, bool);

/// The chats read so far, by pane.
#[derive(Default)]
pub(super) struct Titles {
    read: HashMap<String, Read>,
    offers: HashMap<String, Offer>,
    /// When to try again the spaces that could not be renamed.
    retry_at: HashMap<SpaceKey, Instant>,
}

/// An agent's title for a space the person named.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Offer {
    space: SpaceKey,
    name: String,
    given: SpaceTitle,
}

impl Offer {
    /// What the person called the space.
    pub(crate) fn name(&self) -> &str {
        &self.name
    }

    pub(crate) fn title(&self) -> &str {
        &self.given.title
    }
}

/// A space as the sidebar shows it now.
pub(super) struct Shown {
    pub(super) label: String,
    pub(super) custom: bool,
    /// Whether the core's shared document says an agent gave the name, as
    /// when the remote control daemon took a title with no window open.
    titled: bool,
    /// Whether it is a linked worktree's; `None` until Git answered.
    linked: Option<bool>,
}

impl AutoRenameClaims {
    /// Who gave the space `key` the name it shows.
    fn standing(&self, key: &SpaceKey, shown: &Shown) -> Space {
        if shown.linked != Some(true) || self.refused.contains(key) {
            return Space::Kept;
        }
        let named = Space::Named {
            title: shown.label.clone(),
        };
        if self.manual.contains(key) {
            return named;
        }
        let is = |given: &HashMap<SpaceKey, String>| given.get(key) == Some(&shown.label);
        if !shown.custom || generated_workspace(&shown.label) || is(&self.from_prompt) {
            return Space::Unnamed;
        }
        if shown.titled || is(&self.titled) {
            return Space::Titled {
                title: shown.label.clone(),
            };
        }
        named
    }

    /// Whether `given` should name the space `key` at `standing`, which it
    /// is asked once: two chats naming each other's title would not end.
    fn takes(&self, key: &SpaceKey, standing: &Space, given: &SpaceTitle) -> bool {
        let fits = match standing {
            Space::Unnamed => true,
            Space::Titled { title } => *title != given.title && given.over.as_ref() == Some(title),
            Space::Named { .. } | Space::Kept => false,
        };
        fits && self
            .taken
            .get(key)
            .is_none_or(|taken| taken.len() < MAX_TITLES && !taken.contains(given))
    }

    /// Records that the space `key` was asked to take `given`.
    fn took(&mut self, key: &SpaceKey, given: SpaceTitle) {
        self.taken.entry(key.clone()).or_default().insert(given);
    }

    /// `given` as an offer for the space `key` at `standing`, when the
    /// person named it, the agent was asked about that very name, and they
    /// have not taken it already.
    fn offers(&self, key: &SpaceKey, standing: &Space, given: SpaceTitle) -> Option<Offer> {
        let Space::Named { title: name } = standing else {
            return None;
        };
        let taken = || {
            self.taken
                .get(key)
                .is_some_and(|taken| taken.contains(&given))
        };
        (given.title != *name && given.over.as_ref() == Some(name) && !taken()).then(|| Offer {
            space: key.clone(),
            name: name.clone(),
            given,
        })
    }
}

impl SheprdWindow {
    /// Runs every tick, ahead of naming by a background agent.
    pub(super) fn poll_space_titles(&mut self, cx: &mut Context<Self>) {
        if !self.config.features.acp_chats {
            return;
        }
        self.recall_refusals(cx);
        let mut chats = Vec::new();
        let mut unknown = Vec::new();
        for pane in self.chats.panes() {
            if !pane.attached() {
                continue;
            }
            let Some((key, _)) = self.auto_rename_space_of(&pane.target, cx) else {
                continue;
            };
            let Some(shown) = self.shown_space(&key, cx) else {
                continue;
            };
            if shown.linked.is_none() {
                unknown.push(pane.target.pane_id.clone());
                continue;
            }
            let transcript = pane.session.transcript();
            let given = transcript
                .thread
                .as_ref()
                .and_then(|thread| thread.space_title.as_ref())
                .and_then(|given| {
                    Some(SpaceTitle {
                        title: space::title(&given.title)?,
                        over: given.over.clone(),
                    })
                });
            chats.push((pane.target.pane_id.clone(), key, shown, given));
        }
        // Its prompts say nothing of the name rather than that it stays.
        for pane in unknown {
            if let Some(chat) = self.chats.pane_mut(&pane) {
                chat.space = None;
            }
        }
        self.auto_rename
            .titles
            .read
            .retain(|pane, _| chats.iter().any(|(known, ..)| known == pane));
        if chats.is_empty() {
            self.auto_rename.titles.offers.clear();
            return;
        }
        // Every chat of a space tells who named it before any is answered.
        for (pane, key, shown, _) in &chats {
            self.trace_name(pane, key, shown, cx);
        }
        let mut offers = HashMap::new();
        for (pane, key, shown, given) in chats {
            let claims = cx.default_global::<AutoRenameClaims>();
            let standing = claims.standing(&key, &shown);
            if let Some(given) = given {
                if claims.takes(&key, &standing, &given) {
                    self.give_title(&key, given, cx);
                } else if let Some(offer) = claims.offers(&key, &standing, given) {
                    offers.insert(pane.clone(), offer);
                }
            }
            if let Some(chat) = self.chats.pane_mut(&pane) {
                chat.space = Some(standing);
            }
        }
        if self.auto_rename.titles.offers != offers {
            self.auto_rename.titles.offers = offers;
            cx.notify();
        }
    }

    /// Calls the space `key` the title its agent gave. One that cannot be
    /// asked for now, as while a connection is lost, is tried again.
    fn give_title(&mut self, key: &SpaceKey, given: SpaceTitle, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        let retry_at = &mut self.auto_rename.titles.retry_at;
        retry_at.retain(|_, at| now < *at);
        if retry_at.contains_key(key) {
            return;
        }
        match self.rename_space(key, &given.title, cx) {
            Ok(()) => cx.default_global::<AutoRenameClaims>().took(key, given),
            Err(error) => {
                tracing::info!(%error, "Cannot give a space its agent's title yet");
                let retry_at = &mut self.auto_rename.titles.retry_at;
                retry_at.insert(key.clone(), now + RETRY);
            }
        }
    }

    /// The agent's title on offer in the chat `pane`.
    pub(crate) fn space_title_offer(&self, pane: &str) -> Option<&Offer> {
        self.auto_rename.titles.offers.get(pane)
    }

    /// Calls the space the title `offer` holds, as the person chose in the
    /// chat `pane`. From then on it is the agent's title, which a later one
    /// may replace. The offer stays when the space cannot be renamed.
    pub(crate) fn take_space_title(&mut self, pane: &str, offer: &Offer, cx: &mut Context<Self>) {
        // It may have changed or gone since it was drawn.
        if self.space_title_offer(pane) != Some(offer) {
            return;
        }
        cx.notify();
        if let Err(error) = self.rename_space(&offer.space, offer.title(), cx) {
            self.local_error = Some(error.localize());
            return;
        }
        let claims = cx.default_global::<AutoRenameClaims>();
        claims.manual.remove(&offer.space);
        claims.took(&offer.space, offer.given.clone());
        self.close_space_offers(&offer.space);
    }

    /// Keeps the name the person gave, and offers no other for the space.
    pub(crate) fn refuse_space_title(&mut self, pane: &str, offer: &Offer, cx: &mut Context<Self>) {
        if self.space_title_offer(pane) != Some(offer) {
            return;
        }
        let claims = cx.default_global::<AutoRenameClaims>();
        claims.refused.insert(offer.space.clone());
        if let Some(refusal) = self.refusal(&offer.space, &offer.name) {
            KnownNames::record(List::Refused, refusal, cx);
        }
        self.close_space_offers(&offer.space);
        cx.notify();
    }

    /// Shows an offer in the preview's chat `pane`.
    #[cfg(feature = "integration-test")]
    pub(crate) fn preview_space_offer(&mut self, pane: &str, name: &str, title: &str) {
        let offer = Offer {
            space: SpaceKey::Herdr {
                endpoint_id: String::new(),
                boot_id: String::new(),
                workspace_id: String::new(),
            },
            name: name.to_owned(),
            given: SpaceTitle {
                title: title.to_owned(),
                over: Some(name.to_owned()),
            },
        };
        self.auto_rename.titles.offers.insert(pane.into(), offer);
    }

    /// Forgets all but what is saved, as a restart does.
    #[cfg(test)]
    pub(crate) fn restart_naming_for_test(&mut self, cx: &mut App) {
        self.auto_rename = super::AutoRename::default();
        cx.set_global(AutoRenameClaims::default());
    }

    /// Every chat of the space may offer its own.
    fn close_space_offers(&mut self, space: &SpaceKey) {
        let offers = &mut self.auto_rename.titles.offers;
        offers.retain(|_, offer| offer.space != *space);
    }

    /// The space `key`, called `label`, as it is known across restarts.
    fn known_space(&self, key: &SpaceKey, label: &str) -> Option<KnownSpace> {
        let (scope, id) = match key {
            SpaceKey::Kept {
                scope,
                workspace_id,
            } => (scope.clone(), workspace_id),
            SpaceKey::Herdr {
                endpoint_id,
                workspace_id,
                ..
            } => {
                let mut endpoints = self.endpoints.iter();
                let endpoint = endpoints.find(|endpoint| endpoint.id == *endpoint_id)?;
                (crate::browser::scope(endpoint), workspace_id)
            }
        };
        Some(KnownSpace {
            scope,
            id: id.clone(),
            label: Some(label.to_owned()),
        })
    }

    /// [`Self::known_space`] as a refusal is saved for it: one the app keeps
    /// stays refused whatever it is called.
    fn refusal(&self, key: &SpaceKey, label: &str) -> Option<KnownSpace> {
        let mut space = self.known_space(key, label)?;
        if matches!(key, SpaceKey::Kept { .. }) {
            space.label = None;
        }
        Some(space)
    }

    /// Remembers that an agent gave the Herdr 1 space `key` the name
    /// `label`. For one the app keeps, its record says so (`titled`).
    pub(super) fn note_agent_name(&self, key: &SpaceKey, label: String, cx: &mut App) {
        if let Some(space) = self.known_space(key, &label) {
            KnownNames::record(List::Titled, space, cx);
        }
        let claims = cx.default_global::<AutoRenameClaims>();
        claims.titled.insert(key.clone(), label);
    }

    /// The person names the space `key`: should they type the very name an
    /// agent gave, it is theirs.
    pub(super) fn forget_agent_name(&self, key: &SpaceKey, cx: &mut App) {
        if let Some(space) = self.known_space(key, "") {
            KnownNames::forget(List::Titled, &space, cx);
        }
    }

    /// Takes up the refusals from earlier runs, and keeps the saved ones
    /// under the names their spaces have now, whether or not a chat of
    /// theirs is open.
    fn recall_refusals(&self, cx: &mut App) {
        let mut recalled = Vec::new();
        let mut renamed = Vec::new();
        {
            let Some(names) = cx.try_global::<KnownNames>() else {
                return;
            };
            if names.refused().is_empty() {
                return;
            }
            let claims = cx.try_global::<AutoRenameClaims>();
            let known = |key: &SpaceKey| claims.is_some_and(|claims| claims.refused.contains(key));
            let store = cx.try_global::<Store>();
            for space in names.refused().iter().filter(|space| space.label.is_none()) {
                let key = SpaceKey::Kept {
                    scope: space.scope.clone(),
                    workspace_id: space.id.clone(),
                };
                let open =
                    store.is_some_and(|s| s.kept_workspace(&space.scope, &space.id).is_some());
                if open && !known(&key) {
                    recalled.push(key);
                }
            }
            for (index, endpoint) in self.endpoints.iter().enumerate() {
                let live = if index == self.selected_endpoint {
                    &self.live
                } else {
                    &endpoint.live
                };
                let Some(snapshot) = live
                    .snapshot
                    .as_deref()
                    .filter(|_| live.status.is_connected())
                else {
                    continue;
                };
                let scope = crate::browser::scope(endpoint);
                for space in names.refused().iter().filter(|space| space.scope == scope) {
                    let shown = snapshot
                        .workspaces
                        .iter()
                        .find(|workspace| workspace.workspace_id == space.id);
                    let (Some(shown), Some(label)) = (shown, &space.label) else {
                        continue;
                    };
                    let key = SpaceKey::Herdr {
                        endpoint_id: endpoint.id.clone(),
                        boot_id: snapshot.boot_id.clone(),
                        workspace_id: space.id.clone(),
                    };
                    // One not known this run under another name is another
                    // space, which took the ID after the daemon restarted.
                    match (known(&key), *label == shown.label) {
                        (true, false) => renamed.push(KnownSpace {
                            label: Some(shown.label.clone()),
                            ..space.clone()
                        }),
                        (false, true) => recalled.push(key),
                        _ => {}
                    }
                }
            }
        }
        for space in renamed {
            KnownNames::record(List::Refused, space, cx);
        }
        if !recalled.is_empty() {
            let claims = cx.default_global::<AutoRenameClaims>();
            claims.refused.extend(recalled);
        }
    }

    /// Records that an agent or the chat's first prompt gave its space the
    /// name it shows, when the app does not know who did. A title of the
    /// chat's that matches the name proves nothing: the agent is told the
    /// name, and may repeat one the person gave.
    fn trace_name(&mut self, pane: &str, key: &SpaceKey, shown: &Shown, cx: &mut App) {
        let Some(chat) = self.chats.pane(pane) else {
            return;
        };
        let transcript = chat.session.transcript();
        let read = (shown.label.clone(), !transcript.entries.is_empty());
        if self.auto_rename.titles.read.get(pane) == Some(&read) {
            return;
        }
        let saved = self
            .known_space(key, &shown.label)
            .is_some_and(|space| KnownNames::holds(List::Titled, &space, cx));
        self.auto_rename.titles.read.insert(pane.to_owned(), read);
        let claims = cx.default_global::<AutoRenameClaims>();
        if claims.manual.contains(key)
            || !matches!(claims.standing(key, shown), Space::Named { .. })
        {
            return;
        }
        if saved
            && let SpaceKey::Kept {
                scope,
                workspace_id,
            } = key
        {
            // Remembered before the shared document said who gave a name:
            // moved there, once. From then on only the document tells, as
            // the person may take the name for theirs from elsewhere.
            Store::update(cx, |store| {
                store.title_kept(scope, workspace_id, &shown.label)
            });
            self.forget_agent_name(key, cx);
        } else if saved {
            claims.titled.insert(key.clone(), shown.label.clone());
        } else if first_prompt_label(transcript).as_ref() == Some(&shown.label) {
            claims.from_prompt.insert(key.clone(), shown.label.clone());
        }
    }

    /// The space `key` as it shows now, unless it is gone.
    pub(super) fn shown_space(&self, key: &SpaceKey, cx: &App) -> Option<Shown> {
        match key {
            SpaceKey::Kept {
                scope,
                workspace_id,
            } => {
                let store = cx.try_global::<Store>()?;
                let kept = store.kept_workspace(scope, workspace_id)?;
                let cwd = self
                    .core_workspace_cwd(store, scope, workspace_id)
                    .unwrap_or(&kept.cwd);
                Some(Shown {
                    label: kept.label.clone(),
                    custom: kept.custom,
                    titled: kept.titled,
                    linked: self.core_terminals.linked_worktree(scope, cwd),
                })
            }
            SpaceKey::Herdr {
                endpoint_id,
                boot_id,
                workspace_id,
            } => {
                let index = self
                    .endpoints
                    .iter()
                    .position(|endpoint| endpoint.id == *endpoint_id)?;
                let live = if index == self.selected_endpoint {
                    &self.live
                } else {
                    &self.endpoints[index].live
                };
                let snapshot = live.snapshot.as_deref().filter(|snapshot| {
                    live.status.is_connected() && snapshot.boot_id == *boot_id
                })?;
                let workspace = snapshot
                    .workspaces
                    .iter()
                    .find(|workspace| workspace.workspace_id == *workspace_id)?;
                Some(Shown {
                    label: workspace.label.clone(),
                    custom: workspace.custom_label,
                    titled: false,
                    linked: Some(
                        workspace
                            .worktree
                            .as_ref()
                            .is_some_and(|worktree| worktree.is_linked_worktree),
                    ),
                })
            }
        }
    }
}
