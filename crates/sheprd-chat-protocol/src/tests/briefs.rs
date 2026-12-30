use serde_json::json;

use super::*;

fn mark(transcript: &mut Transcript, entry: u64, from: Option<Agent>) -> Result<()> {
    transcript.apply(&Change::Brief {
        brief: Brief {
            entry: EntryId(entry),
            from,
        },
    })
}

#[test]
fn a_brief_marks_a_prompt_already_pushed() {
    let mut transcript = Transcript::new("Claude");
    transcript
        .apply(&Change::Push {
            entry: user(1, "Brief"),
        })
        .unwrap();
    mark(&mut transcript, 1, Some(Agent::Claude)).unwrap();
    assert_eq!(
        transcript.brief(EntryId(1)).unwrap().from,
        Some(Agent::Claude)
    );
    // Marked again: replaced, not kept twice.
    mark(&mut transcript, 1, None).unwrap();
    assert_eq!(
        transcript.briefs,
        [Brief {
            entry: EntryId(1),
            from: None
        }]
    );
}

#[test]
fn only_a_prompt_can_be_a_brief() {
    let mut transcript = Transcript::new("Claude");
    transcript
        .apply(&Change::Push {
            entry: agent(1, "Answer"),
        })
        .unwrap();
    let error = mark(&mut transcript, 1, None).unwrap_err();
    assert!(matches!(
        error,
        Error::Brief(brief::Error::NotPrompt(EntryId(1)))
    ));
    let error = mark(&mut transcript, 2, None).unwrap_err();
    assert!(matches!(
        error,
        Error::Brief(brief::Error::NotPrompt(EntryId(2)))
    ));
    assert!(transcript.briefs.is_empty());
}

#[test]
fn briefs_are_bounded() {
    let mut transcript = Transcript::new("Claude");
    for id in 1..=MAX_BRIEFS as u64 + 1 {
        transcript
            .apply(&Change::Push {
                entry: user(id, "Brief"),
            })
            .unwrap();
    }
    for id in 1..=MAX_BRIEFS as u64 {
        mark(&mut transcript, id, None).unwrap();
    }
    let error = mark(&mut transcript, MAX_BRIEFS as u64 + 1, None).unwrap_err();
    assert!(matches!(error, Error::Brief(brief::Error::Limit)));
    assert_eq!(transcript.briefs.len(), MAX_BRIEFS);
}

#[test]
fn truncating_drops_the_briefs_of_dropped_entries() {
    let mut transcript = Transcript::new("Claude");
    for id in 1..=3 {
        transcript
            .apply(&Change::Push {
                entry: user(id, "Brief"),
            })
            .unwrap();
        mark(&mut transcript, id, None).unwrap();
    }
    transcript
        .apply(&Change::Truncate { before: EntryId(3) })
        .unwrap();
    assert_eq!(
        transcript.briefs,
        [Brief {
            entry: EntryId(3),
            from: None
        }]
    );
}

#[test]
fn a_transcript_without_briefs_reads_and_writes_as_before() {
    let transcript = Transcript::new("Claude");
    let value = serde_json::to_value(&transcript).unwrap();
    assert!(value.get("briefs").is_none());
    let older: Transcript = serde_json::from_value(json!({"agent": "Claude"})).unwrap();
    assert!(older.briefs.is_empty());
}

#[test]
fn a_brief_has_a_stable_wire_form() {
    let change = Change::Brief {
        brief: Brief {
            entry: EntryId(7),
            from: Some(Agent::Codex),
        },
    };
    let value = serde_json::to_value(&change).unwrap();
    assert_eq!(
        value,
        json!({"change": "brief", "brief": {"entry": 7, "from": "codex"}})
    );
    assert_eq!(serde_json::from_value::<Change>(value).unwrap(), change);
    let unknown: Brief = serde_json::from_value(json!({"entry": 7})).unwrap();
    assert_eq!(unknown.from, None);
}

#[test]
fn creator_survives_follow_up_and_delta_without_leaking_the_socket_name() {
    let endpoint = EndpointId::random();
    let mut chat = Transcript::new("Codex");
    chat.creator = Some(endpoint.chat_target());
    chat.delegation = Some(brief::DelegatedTask::new(
        brief::Delegation {
            endpoint: EndpointId::random(),
            started_ms: 1,
        },
        "Prompt",
    ));
    for id in 1..=2 {
        chat.apply(&Change::Push {
            entry: user(id, "Prompt"),
        })
        .unwrap();
    }
    assert!(chat.delegation.is_none());
    let mut restored = Transcript::new("Codex");
    let json = serde_json::to_string(&chat.meta()).unwrap();
    assert!(!json.contains(endpoint.as_str()));
    restored.apply_meta(serde_json::from_str(&json).unwrap());
    assert_eq!(restored.creator, Some(endpoint.chat_target()));
}

#[test]
fn automatic_follow_up_survives_truncation_and_reconnect() {
    let mut chat = Transcript::new("Claude");
    chat.creator = Some("caller".into());
    chat.apply(&Change::Push {
        entry: user(1, "Review"),
    })
    .unwrap();
    mark(&mut chat, 1, None).unwrap();
    let update = format!(
        "{}\n\nacme/app#662 (https://github.com/acme/app/pull/662):\n- A check failed.",
        Automatic::PullRequests.header()
    );
    chat.apply(&Change::Push {
        entry: user(2, &update),
    })
    .unwrap();
    chat.apply(&Change::Truncate { before: EntryId(2) })
        .unwrap();
    assert_eq!(chat.agent_prompt_history(1), Some(EntryId(2)));
    chat.apply(&Change::Truncate { before: EntryId(3) })
        .unwrap();
    let mut restored = Transcript::new("Claude");
    restored
        .apply_meta(serde_json::from_value(serde_json::to_value(chat.meta()).unwrap()).unwrap());
    assert_eq!(restored.agent_prompt_history(0), Some(EntryId(2)));
    // An unmarked prompt ends nesting even after it leaves the transcript.
    restored
        .apply(&Change::Push {
            entry: user(3, "My question"),
        })
        .unwrap();
    assert_eq!(restored.agent_prompt_history(1), None);
    restored
        .apply(&Change::Truncate { before: EntryId(4) })
        .unwrap();
    restored
        .apply(&Change::Push {
            entry: user(4, "Another brief"),
        })
        .unwrap();
    mark(&mut restored, 4, None).unwrap();
    assert_eq!(restored.agent_prompt_history(1), None);
}

#[test]
fn evicting_brief_marks_does_not_lose_or_invent_agent_ownership() {
    for person in [false, true] {
        let mut chat = Transcript::new("Claude");
        chat.creator = Some("caller".into());
        for id in 1..=MAX_BRIEFS as u64 + 5 {
            chat.apply(&Change::Push {
                entry: user(id, "Review"),
            })
            .unwrap();
            if person && id == 2 {
                continue;
            }
            chat.make_room_for_brief();
            mark(&mut chat, id, None).unwrap();
        }
        assert_eq!(chat.briefs.len(), MAX_BRIEFS);
        assert_eq!(
            chat.agent_prompt_history(chat.entries.len()).is_some(),
            !person
        );
        chat.apply(&Change::Truncate { before: EntryId(8) })
            .unwrap();
        assert_eq!(
            chat.agent_prompt_history(chat.entries.len()).is_some(),
            !person
        );
    }
}

#[test]
fn dropping_startup_messages_preserves_a_brief_but_never_a_guests_prompt() {
    let mut chat = Transcript::new("Claude");
    chat.creator = Some("caller".into());
    chat.apply(&Change::Push {
        entry: agent(1, "Ready"),
    })
    .unwrap();
    chat.apply(&Change::Push {
        entry: user(2, "Brief"),
    })
    .unwrap();
    mark(&mut chat, 2, None).unwrap();
    chat.apply(&Change::Truncate { before: EntryId(2) })
        .unwrap();
    assert_eq!(chat.agent_prompt_history(1), Some(EntryId(2)));
    let mut entry = user(3, "Brief");
    if let EntryKind::User { guest, .. } = &mut entry.kind {
        *guest = Some(Guest::new("Sam", "chat"));
    }
    chat.apply(&Change::Push { entry }).unwrap();
    mark(&mut chat, 3, None).unwrap();
    chat.apply(&Change::Truncate { before: EntryId(4) })
        .unwrap();
    assert!(chat.agent_prompt_history(0).is_none());
}
