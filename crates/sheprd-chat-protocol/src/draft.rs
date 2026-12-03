//! Multi-device drafts: what the person typed in a chat's composer and has
//! not sent, shared by every client of the chat, so a message begun on one
//! device is finished on another. The chat program keeps the latest edit
//! any composer sent; each composer follows it with [`DraftSync`].

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{Command, MAX_PROMPT_SIZE};

/// The composer that wrote a draft, chosen at random by each composer, so
/// it knows its own edits when they come back.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct EditorId(pub Uuid);

impl EditorId {
    pub fn random() -> Self {
        Self(Uuid::new_v4())
    }
}

/// The unsent text of a chat (revision 7). A program that keeps drafts
/// starts with an empty one from no editor; empty text is no draft.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct Draft {
    pub text: String,
    pub editor: EditorId,
}

impl Draft {
    /// Whether a program takes `text` as a draft.
    pub fn fits(text: &str) -> bool {
        text.len() <= MAX_PROMPT_SIZE
    }
}

/// One composer's side of the shared draft: which of the program's drafts
/// it shows, and which of its own edits the program has yet to hear.
///
/// The composer names the text it opened with in [`Self::restored`], reports
/// the program's draft with [`Self::observe`] whenever the transcript may have
/// changed, asks [`Self::edited`] a moment after typing stops, and reports
/// with [`Self::delivered`] whether that edit reached the program. A draft
/// another composer wrote replaces the text only while this one has no edit
/// of its own waiting or on its way; otherwise that edit, sent next, wins.
#[derive(Debug)]
pub struct DraftSync {
    editor: EditorId,
    /// The text the composer opened with, which another composer's draft
    /// may replace at first sight; words typed since, it may not.
    restored: String,
    /// The text the program holds as far as this composer knows: what it
    /// last delivered or took; `None` until it first saw the program's draft.
    synced: Option<String>,
    /// The edit on its way to the program, until it is delivered or fails.
    sending: Option<String>,
    /// The latest edit this composer sent: when it comes back, the program
    /// holds it, whatever this composer took meanwhile.
    last_sent: Option<String>,
    /// The program's draft as last observed.
    seen: Option<Draft>,
}

impl Default for DraftSync {
    fn default() -> Self {
        Self::new()
    }
}

impl DraftSync {
    pub fn new() -> Self {
        Self {
            editor: EditorId::random(),
            restored: String::new(),
            synced: None,
            sending: None,
            last_sent: None,
            seen: None,
        }
    }

    pub fn editor(&self) -> EditorId {
        self.editor
    }

    /// The text the composer opened with, such as a draft kept on this
    /// device; ignored once the program's draft was seen.
    pub fn restored(&mut self, text: &str) {
        if self.seen.is_none() && self.synced.is_none() {
            text.clone_into(&mut self.restored);
        }
    }

    /// Takes the program's draft, `None` from a program that keeps none,
    /// while the composer holds `typed`; returns the text the composer
    /// should hold instead, when it should change.
    pub fn observe(&mut self, draft: Option<&Draft>, typed: &str) -> Option<String> {
        if self.seen.as_ref() == draft {
            return None;
        }
        let Some(draft) = draft else {
            self.seen = None;
            return None;
        };
        if draft.editor == self.editor {
            self.seen = Some(draft.clone());
            return self.came_back(draft, typed);
        }
        // A program's first draft, empty: nothing to take, and whatever is
        // typed here is sent next, even into a program that just restarted.
        if draft.editor == EditorId::default() {
            self.seen = Some(draft.clone());
            self.synced = Some(draft.text.clone());
            return None;
        }
        // An edit on its way lands after this draft, or this draft after it;
        // which, the program says once the edit arrives. Until then the
        // draft stays unseen, to be weighed again.
        if self.sending.is_some() {
            return None;
        }
        self.seen = Some(draft.clone());
        // At first sight another composer's draft, even cleared, is newer
        // than the text this one opened with, but not than words typed
        // since; later, only while nothing waits to be sent.
        let take = match &self.synced {
            None => typed == self.restored,
            Some(synced) => synced == typed,
        };
        if !take {
            return None;
        }
        self.synced = Some(draft.text.clone());
        (draft.text != typed).then(|| draft.text.clone())
    }

    /// This composer's own edit, back from the program. An older one changes
    /// nothing; the latest means the program holds it, so a draft taken from
    /// another composer in the meantime gives way to it.
    fn came_back(&mut self, draft: &Draft, typed: &str) -> Option<String> {
        if self.last_sent.as_deref() != Some(draft.text.as_str()) {
            return None;
        }
        if self.sending.as_deref() == Some(draft.text.as_str()) {
            self.sending = None;
        }
        let unsent = self.sending.is_some() || self.synced.as_deref() != Some(typed);
        self.synced = Some(draft.text.clone());
        (!unsent && draft.text != typed).then(|| draft.text.clone())
    }

    /// The command that tells the program the composer now holds `typed`,
    /// when it does not know yet; `None` also while the program keeps no
    /// drafts or the text is too long to share.
    pub fn edited(&mut self, typed: &str) -> Option<Command> {
        self.seen.as_ref()?;
        let known = self.sending.as_deref().or(self.synced.as_deref());
        if known == Some(typed) || (known.is_none() && typed.is_empty()) || !Draft::fits(typed) {
            return None;
        }
        self.sending = Some(typed.to_owned());
        self.last_sent = Some(typed.to_owned());
        Some(Command::SetDraft {
            text: typed.to_owned(),
            editor: self.editor,
        })
    }

    /// Whether the edit of `text` reached the program. One that did not is
    /// sent again with the next edit or draft seen.
    pub fn delivered(&mut self, text: &str, reached: bool) {
        if self.sending.as_deref() == Some(text) {
            self.sending = None;
        }
        if reached {
            self.synced = Some(text.to_owned());
        }
    }
}
