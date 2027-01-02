//! A desktop Moltis worker resumes a private Sheprd session by UUID. Its
//! terminal, socket and process epoch can all be new after a daemon reboot.
//! Never use the model label, workspace or last active chat as an identity.
use super::{Drafts, Place};
use crate::{
    SheprdWindow,
    chat::{
        ChatInput, chats::ChatPane, models::is_moltis, start::PROFILE, view::sign_in::wants_code,
    },
};
use gpui::App;
use sheprd_chat_protocol::thread::ThreadId;
use uuid::Uuid;

#[derive(Debug)]
pub(in crate::chat) struct Binding {
    pub(super) key: String,
    id: Option<ThreadId>,
}

fn thread(key: &str) -> Option<Uuid> {
    let rest = key
        .strip_prefix("moltis:local:")?
        .strip_prefix(PROFILE)?
        .strip_prefix(':')?;
    Uuid::try_parse(rest.split(':').next()?)
        .ok()
        .filter(|id| !id.is_nil())
}

impl Drafts {
    /// A pane ID may have been reassigned to a different chat. Keep its old
    /// draft recoverable without marking the new chat or merging their text.
    pub(super) fn detach_other_thread(&mut self, place: &Place, key: &str) {
        if let Some(draft) = self
            .drafts
            .iter_mut()
            .find(|d| d.place == *place && d.chat != key)
            && let Some(thread) = thread(&draft.chat)
        {
            draft.place = Place::LocalMoltis { thread };
        }
    }

    /// The chat at `place` goes on under another key: its draft follows, as
    /// stored, so a key typed for a sign-in is never read from the composer.
    fn rekey(cx: &mut App, place: &Place, old: &str, new: &str) {
        let held = cx
            .try_global::<Self>()
            .is_some_and(|drafts| drafts.text(place, old).is_some());
        if !held || old == new {
            return;
        }
        let drafts = cx.global_mut::<Self>();
        for draft in &mut drafts.drafts {
            if draft.place == *place && draft.chat == old {
                new.clone_into(&mut draft.chat);
            }
        }
        drafts.dirty = true;
        Self::save_soon(cx);
    }

    pub(super) fn restore_thread(
        cx: &mut App,
        place: &Place,
        key: &str,
        endpoint: &str,
    ) -> Option<(String, u64)> {
        let drafts = cx.try_global::<Self>()?;
        if let Some((text, version)) = drafts.text(place, key) {
            return Some((text.to_owned(), version));
        }
        // The old endpoint-only format may be upgraded only in the same
        // pane, on the same socket. It cannot identify a replacement socket.
        let index = drafts
            .drafts
            .iter()
            .rposition(|d| d.chat == key)
            .or_else(|| {
                drafts
                    .drafts
                    .iter()
                    .position(|d| d.place == *place && d.chat == endpoint)
            });
        let Some(index) = index else {
            if drafts.at_place(place).is_some() {
                Self::record(cx, place, key, "", None);
            }
            return None;
        };
        let drafts = cx.global_mut::<Self>();
        drafts.detach_other_thread(place, key);
        let mut draft = drafts.drafts.remove(index);
        draft.place = place.clone();
        key.clone_into(&mut draft.chat);
        let restored = (draft.text.clone(), draft.version);
        drafts.drafts.retain(|d| d.place != *place);
        drafts.drafts.push(draft);
        drafts.refresh_marks();
        drafts.dirty = true;
        Self::save_soon(cx);
        Some(restored)
    }
}

impl ChatPane {
    pub(in crate::chat) fn draft_chat(&self) -> &str {
        self.draft_thread
            .as_ref()
            .map_or_else(|| self.target.endpoint.as_str(), |binding| &binding.key)
    }

    fn local_thread(&self) -> Option<&str> {
        let transcript = self.session.transcript();
        if !self.target.is_local() || !is_moltis(transcript) || self.input() != ChatInput::Composer
        {
            return None;
        }
        Some(transcript.session.as_ref()?.id.as_str())
    }

    /// The binding for the conversation this pane shows now, when it is a
    /// local Moltis session.
    fn thread_binding(&self) -> Option<Binding> {
        let id = self.local_thread()?;
        if Uuid::try_parse(id).map_or(true, |id| id.is_nil()) {
            return None;
        }
        let thread = self.session.transcript().thread.as_ref().map(|t| t.id);
        let key = match thread {
            Some(thread) => format!("moltis:local:{PROFILE}:{thread}:{id}"),
            None => format!("moltis:local:{PROFILE}:{id}"),
        };
        Some(Binding { key, id: thread })
    }

    /// Whether the bound conversation goes on here, with another agent or
    /// session holding it: a thread keeps its id across both.
    fn draft_thread_continues(&self) -> bool {
        self.draft_thread.as_ref().is_some_and(|binding| {
            binding.id.is_some()
                && binding.id == self.session.transcript().thread.as_ref().map(|t| t.id)
        })
    }

    pub(in crate::chat) fn draft_matches_thread(&self) -> bool {
        self.draft_thread.as_ref().is_none_or(|binding| {
            binding.id == self.session.transcript().thread.as_ref().map(|t| t.id)
                && binding.key.rsplit_once(':').map(|(_, id)| id) == self.local_thread()
        })
    }
}

impl SheprdWindow {
    pub(in crate::chat) fn bind_chat_draft_threads(&mut self, cx: &mut App) {
        let mut early_edits = Vec::new();
        let mut rekeyed = Vec::new();
        for pane in self.chats.panes_mut() {
            if !pane.attached() || !pane.session.catch_up.current() {
                continue;
            }
            if pane.draft_thread.is_some() {
                if pane.draft_matches_thread() {
                    continue;
                }
                // A new worker sometimes publishes its session after the
                // startup snapshot. Do not unbind during that gap.
                let t = pane.session.transcript();
                if is_moltis(t) && t.session.is_none() {
                    continue;
                }
                if pane.draft_thread_continues() {
                    // Same conversation, so what is typed and attached stays.
                    let old = pane.draft_chat().to_owned();
                    pane.draft_thread = pane.thread_binding();
                    pane.sign_in.models = None;
                    let new = pane.draft_chat().to_owned();
                    rekeyed.push((pane.target.clone(), old, new));
                    continue;
                }
                pane.draft_thread = None;
                pane.composer = None;
                pane.composer_typed = None;
                pane.attachments.clear();
                pane.sign_in = Default::default();
            }
            let Some(binding) = pane.thread_binding() else {
                continue;
            };
            pane.draft_thread = Some(binding);
            // A sign-in just ended: its key is cleared, and the message set
            // aside put back and saved, once the sign-in is followed.
            if pane.sign_in.asking() && !wants_code(pane) {
                continue;
            }
            // A user may have begun typing while the worker started. Keep
            // what they typed and migrate the endpoint-only draft in place.
            if let Some(input) = &pane.composer {
                if !input.read(cx).text().is_empty() || wants_code(pane) {
                    early_edits.push(pane.target.pane_id.clone());
                } else {
                    pane.composer = None;
                    pane.composer_typed = None;
                }
            }
        }
        for (target, old, new) in rekeyed {
            if let Some(place) = self.chat_draft_place(&target) {
                Drafts::rekey(cx, &place, &old, &new);
            }
        }
        for pane_id in early_edits {
            self.save_chat_draft(&pane_id, cx);
        }
    }
}
