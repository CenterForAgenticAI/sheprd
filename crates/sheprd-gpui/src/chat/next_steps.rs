//! When the desktop chat offers its agent's suggested next messages
//! (`::next`, `docs/rich-chat.md`, Suggested next message) as chips above
//! the composer, as the phone apps do. While an agent that took over the
//! chat waits for a prompt to receive the conversation, a chip sends one.

use super::rich::Fence;
use crate::i18n::fl;
use sheprd_chat_protocol::{
    Author, EntryId, EntryKind, Status, Transcript,
    directive::{self, Directive},
    next_step::{collect, next_line},
};

/// The suggestions a chat offers, main first, and the agent message they
/// came with, which dismissing them is remembered by.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Offer {
    pub(crate) entry: EntryId,
    pub(crate) steps: Vec<String>,
}

/// The suggestions `text`'s `::next` lines outside code offer, main first.
pub(crate) fn steps(text: &str) -> Vec<String> {
    if !text.contains("::next") {
        return Vec::new();
    }
    let mut fence: Option<Fence<'_>> = None;
    collect(text.lines().filter_map(|line| {
        match &fence {
            Some(open) => {
                if open.closes(line) {
                    fence = None;
                }
                return None;
            }
            None => {
                fence = Fence::open(line);
                if fence.is_some() {
                    return None;
                }
                // Text beside a bubble's effect name may open a code fence;
                // the opening line itself is still prose.
                if let Some(Directive::Bubble(opening)) = directive::line(line)
                    && !opening.closed
                {
                    fence = Fence::open(opening.text);
                }
            }
        }
        next_line(line)
    }))
}

/// The suggestions `transcript` offers: the last agent message's, when
/// nothing was said after it, the turn is over with nothing waiting on the
/// person, and it is not the one `dismissed`. An agent that took over
/// and has not had a prompt since offers one to continue with, as it is
/// handed the conversation only with a prompt. The composer offers them
/// only while empty.
pub(crate) fn offer(transcript: &Transcript, dismissed: Option<EntryId>) -> Option<Offer> {
    if transcript.status != Status::Idle
        || transcript.turn.is_some()
        || transcript.read_only
        || !transcript.permissions.is_empty()
        || !transcript.queued.is_empty()
    {
        return None;
    }
    for entry in transcript.entries.iter().rev() {
        match &entry.kind {
            EntryKind::User { .. }
            | EntryKind::Image {
                author: Author::User,
                ..
            } => return None,
            EntryKind::Agent { text } => {
                if Some(entry.id) == dismissed {
                    return None;
                }
                let steps = steps(text);
                return (!steps.is_empty()).then_some(Offer {
                    entry: entry.id,
                    steps,
                });
            }
            EntryKind::Handoff(handoff) => {
                if handoff.kept == 0 || Some(entry.id) == dismissed {
                    return None;
                }
                return Some(Offer {
                    entry: entry.id,
                    steps: vec![fl!("chat-next-continue")],
                });
            }
            _ => {}
        }
    }
    None
}
