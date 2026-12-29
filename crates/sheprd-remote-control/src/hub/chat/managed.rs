//! Whether another agent runs a chat, so phones list it under that agent
//! instead of as one more chat for the person to look after.

use sheprd_chat_protocol::{Automatic, EntryKind, Transcript};

/// Whether an agent started the chat and wrote every prompt in it so far.
/// Once the person, or a guest, prompts it, the chat is theirs.
pub(super) fn managed(transcript: &Transcript) -> bool {
    // Set before the brief is sent, outlives a truncation, and ends with the
    // second prompt.
    if transcript.delegation.is_some() {
        return true;
    }
    // A prompt of the person's may be among those no longer here.
    if transcript.creator.is_none() || transcript.truncated {
        return false;
    }
    let mut prompts = transcript
        .entries
        .iter()
        .filter_map(|entry| match &entry.kind {
            EntryKind::User { text, guest, .. } => Some(
                guest.is_none()
                    && (transcript.brief(entry.id).is_some() || Automatic::of(text).is_some()),
            ),
            _ => None,
        })
        .peekable();
    prompts.peek().is_some() && prompts.all(|agent| agent)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use sheprd_chat_protocol::{
        Brief, Change, Entry, EntryId,
        brief::{DelegatedTask, Delegation},
    };

    fn prompt(transcript: &mut Transcript, id: u64, brief: bool) {
        let id = EntryId(id);
        let entry = Entry {
            id,
            kind: EntryKind::User {
                text: "Review the worktree".into(),
                files: 0,
                note: None,
                guest: None,
            },
        };
        transcript.apply(&Change::Push { entry }).unwrap();
        if brief {
            let brief = Brief {
                entry: id,
                from: None,
            };
            transcript.apply(&Change::Brief { brief }).unwrap();
        }
    }

    #[test]
    fn a_chat_is_managed_until_the_person_prompts_it() {
        let mut transcript = Transcript {
            creator: Some("parent".into()),
            ..Transcript::default()
        };
        assert!(!managed(&transcript), "no brief yet");
        prompt(&mut transcript, 1, true);
        assert!(managed(&transcript));
        prompt(&mut transcript, 2, true);
        assert!(managed(&transcript), "its creator wrote again");
        prompt(&mut transcript, 3, false);
        assert!(!managed(&transcript));
    }

    #[test]
    fn a_chat_no_agent_started_is_the_persons() {
        let mut transcript = Transcript::default();
        prompt(&mut transcript, 1, true);
        assert!(!managed(&transcript));
    }

    #[test]
    fn a_truncated_chat_is_managed_only_while_its_brief_is_known_to_be_alone() {
        let mut transcript = Transcript {
            creator: Some("parent".into()),
            delegation: Some(DelegatedTask::new(
                Delegation {
                    endpoint: sheprd_chat_protocol::EndpointId::random(),
                    started_ms: 1,
                },
                "Review",
            )),
            ..Transcript::default()
        };
        prompt(&mut transcript, 1, true);
        transcript.truncated = true;
        assert!(managed(&transcript));
        prompt(&mut transcript, 2, true);
        assert!(!managed(&transcript));
    }
}
