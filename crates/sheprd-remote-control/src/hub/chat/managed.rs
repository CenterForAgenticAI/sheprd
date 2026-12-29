//! Whether another agent runs a chat, so phones list it under that agent
//! instead of as one more chat for the person to look after.

use sheprd_chat_protocol::Transcript;

/// Whether an agent started the chat and wrote every prompt in it so far.
/// Once the person, or a guest, prompts it, the chat is theirs.
pub(super) fn managed(transcript: &Transcript) -> bool {
    // Delegation is known even before the launch prompt arrives.
    transcript.delegation.is_some()
        || transcript
            .agent_prompt_history(transcript.entries.len())
            .is_some()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use sheprd_chat_protocol::{
        Brief, Change, Entry, EntryId, EntryKind,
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
