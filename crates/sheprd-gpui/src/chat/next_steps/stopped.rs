//! The last prompt of this cancelled turn, without attachment captions or
//! the private note. A missing or ineligible prompt never recalls an older one.

use sheprd_chat_protocol::{Automatic, EntryId, EntryKind, Transcript, TurnEnd, assist};

pub(crate) fn prompt(transcript: &Transcript, entry: EntryId) -> Option<&str> {
    let mut entries = transcript.entries.iter().rev();
    let end = entries.find(|e| !matches!(e.kind, EntryKind::Notice { .. }))?;
    if end.id != entry || !matches!(&end.kind, EntryKind::Turn(t) if t.end == TurnEnd::Cancelled) {
        return None;
    }
    for entry in entries {
        match &entry.kind {
            EntryKind::User {
                text,
                files,
                guest: None,
                ..
            } => {
                let text = assist::typed(text, *files);
                return (!text.trim().is_empty() && Automatic::of(text).is_none()).then_some(text);
            }
            EntryKind::Turn(_) | EntryKind::Handoff(_) | EntryKind::User { .. } => return None,
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests;
