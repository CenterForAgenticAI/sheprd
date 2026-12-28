//! Suggested next messages that name one of the owner's text shortcuts
//! (`::next shortcut:ID`, `sheprd_chat_protocol::shortcut_hint`), as a guest
//! reads them. A guest's browser holds none of the owner's shortcuts, so the
//! host writes the title the owner's chip shows in place of the id, and never
//! sends the shortcut's whole text.

use super::redact::Fence;
use crate::control::shortcuts::TextShortcuts;
use sheprd_chat_protocol::{EntryKind, ShortcutHint, Transcript, next_step, shortcut_hint};
use std::{borrow::Cow, sync::Arc};

/// `transcript` with each suggestion naming a shortcut [`titled`] in the
/// agent's replies; the same allocation when there is none.
pub(super) fn named(transcript: Arc<Transcript>, shortcuts: &TextShortcuts) -> Arc<Transcript> {
    let changed: Vec<(usize, String)> = transcript
        .entries
        .iter()
        .enumerate()
        .filter_map(|(index, entry)| match &entry.kind {
            EntryKind::Agent { text } => match titled(text, shortcuts) {
                Cow::Owned(text) => Some((index, text)),
                Cow::Borrowed(_) => None,
            },
            _ => None,
        })
        .collect();
    if changed.is_empty() {
        return transcript;
    }
    let mut transcript = Arc::unwrap_or_clone(transcript);
    for (index, titled) in changed {
        if let Some(entry) = transcript.entries.get_mut(index)
            && let EntryKind::Agent { text } = &mut entry.kind
        {
            *text = titled;
        }
    }
    Arc::new(transcript)
}

/// `text` with the title of the shortcut each `::next shortcut:ID` line
/// outside code names in place of its id. A line naming a shortcut this
/// computer does not hold is left out, as the owner's chat shows no chip for
/// it.
fn titled<'a>(text: &'a str, shortcuts: &TextShortcuts) -> Cow<'a, str> {
    if !text.contains(shortcut_hint::SHORTCUT_PREFIX) {
        return Cow::Borrowed(text);
    }
    let mut kept = String::with_capacity(text.len());
    let mut changed = false;
    let mut fence: Option<Fence> = None;
    for line in text.split_inclusive('\n') {
        let bare = line.trim_end_matches(['\n', '\r']);
        if let Some(open) = fence {
            if open.closes(bare) {
                fence = None;
            }
        } else {
            fence = Fence::open(bare);
            if let Some(step) = next_step::next_line(bare)
                && shortcut_hint::shortcut_id(step).is_some()
            {
                changed = true;
                if let Some(hint) = shortcuts
                    .named_by(step)
                    .and_then(|shortcut| ShortcutHint::new(&shortcut.id, &shortcut.label()))
                {
                    kept.push_str("::next ");
                    kept.push_str(&hint.title);
                    kept.push_str(&line[bare.len()..]);
                }
                continue;
            }
        }
        kept.push_str(line);
    }
    if changed {
        Cow::Owned(kept)
    } else {
        Cow::Borrowed(text)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::control::shortcuts::TextShortcut;
    use sheprd_chat_protocol::{Entry, EntryId};

    fn shortcuts() -> TextShortcuts {
        TextShortcuts::new(
            [TextShortcut {
                id: "8CDB-7AFF".into(),
                title: "Greptile".into(),
                text: "Private prompt text".into(),
                uses: 0,
                pinned: false,
            }],
            1,
        )
    }

    #[test]
    fn a_suggested_shortcut_reads_as_its_title() {
        for (reply, shared) in [
            (
                "Done.\n::next shortcut:8CDB-7AFF\n::next Run it again",
                "Done.\n::next Greptile\n::next Run it again",
            ),
            ("::next[shortcut:8CDB-7AFF]\r\n", "::next Greptile\r\n"),
            (
                "Done.\n::next shortcut:gone\n::next Push",
                "Done.\n::next Push",
            ),
            (
                "```\n::next shortcut:8CDB-7AFF\n```\n::next shortcut:8CDB-7AFF",
                "```\n::next shortcut:8CDB-7AFF\n```\n::next Greptile",
            ),
        ] {
            assert_eq!(titled(reply, &shortcuts()), shared, "{reply:?}");
        }
    }

    #[test]
    fn prose_and_code_stay_as_written() {
        for reply in [
            "Write shortcut:8CDB-7AFF to name it",
            "~~~\n::next shortcut:8CDB-7AFF\n~~~",
            "::next Explain shortcut:8CDB-7AFF",
        ] {
            assert!(
                matches!(titled(reply, &shortcuts()), Cow::Borrowed(text) if text == reply),
                "{reply:?}"
            );
        }
    }

    #[test]
    fn only_the_agents_replies_change() {
        let line = "::next shortcut:8CDB-7AFF";
        let source = Arc::new(Transcript {
            entries: vec![
                Entry {
                    id: EntryId(1),
                    kind: EntryKind::User {
                        guest: None,
                        text: line.into(),
                        files: 0,
                        note: None,
                    },
                },
                Entry {
                    id: EntryId(2),
                    kind: EntryKind::Agent { text: line.into() },
                },
            ],
            ..Transcript::default()
        });
        let shared = named(Arc::clone(&source), &shortcuts());
        assert_eq!(shared.entries[0], source.entries[0]);
        assert_eq!(
            shared.entries[1].kind,
            EntryKind::Agent {
                text: "::next Greptile".into()
            }
        );
        // With nothing left to name, the transcript is not copied.
        assert!(Arc::ptr_eq(
            &named(Arc::clone(&shared), &shortcuts()),
            &shared
        ));
    }
}
