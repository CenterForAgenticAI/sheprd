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
/// The composer reports the program's draft with [`Self::observe`] whenever
/// the transcript may have changed, and asks [`Self::edited`] a moment after
/// typing stops. A draft another composer wrote replaces the text only while
/// this one has no edit of its own waiting to be sent; otherwise that edit,
/// sent next, wins.
#[derive(Debug)]
pub struct DraftSync {
    editor: EditorId,
    /// The text the program holds as far as this composer knows: what it
    /// last sent or took; `None` until it first saw the program's draft.
    synced: Option<String>,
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
            synced: None,
            seen: None,
        }
    }

    pub fn editor(&self) -> EditorId {
        self.editor
    }

    /// Takes the program's draft, `None` from a program that keeps none,
    /// while the composer holds `typed`; returns the text the composer
    /// should hold instead, when it should change.
    pub fn observe(&mut self, draft: Option<&Draft>, typed: &str) -> Option<String> {
        if self.seen.as_ref() == draft {
            return None;
        }
        self.seen = draft.cloned();
        let draft = draft?;
        // This composer's own edit, perhaps older than what it holds now.
        if draft.editor == self.editor {
            return None;
        }
        // A program's first draft, empty: nothing to take, and whatever is
        // typed here is sent next, even into a program that just restarted.
        if draft.editor == EditorId::default() {
            self.synced = Some(draft.text.clone());
            return None;
        }
        // At first sight another composer's draft, even cleared, is newer
        // than one restored here; later, only while nothing waits to be sent.
        let take = self.synced.as_ref().is_none_or(|synced| synced == typed);
        if !take {
            return None;
        }
        self.synced = Some(draft.text.clone());
        (draft.text != typed).then(|| draft.text.clone())
    }

    /// The command that tells the program the composer now holds `typed`,
    /// when it does not know yet; `None` also while the program keeps no
    /// drafts or the text is too long to share.
    pub fn edited(&mut self, typed: &str) -> Option<Command> {
        self.seen.as_ref()?;
        if self.synced.as_deref() == Some(typed) || !Draft::fits(typed) {
            return None;
        }
        self.synced = Some(typed.to_owned());
        Some(Command::SetDraft {
            text: typed.to_owned(),
            editor: self.editor,
        })
    }
}
