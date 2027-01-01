use super::*;

fn user(id: u64, text: &str, files: usize) -> Entry {
    Entry {
        id: EntryId(id),
        kind: EntryKind::User {
            text: text.into(),
            files,
            guest: None,
            note: Some("hidden".into()),
        },
    }
}

#[test]
fn first_prompt_and_steer_stop_before_their_replies() -> Result<(), Error> {
    let entries = [
        user(1, "first", 0),
        Entry {
            id: EntryId(2),
            kind: EntryKind::Agent {
                text: "earlier".into(),
            },
        },
        user(3, "steer secret\n📎 private.file", 1),
        Entry {
            id: EntryId(4),
            kind: EntryKind::Agent {
                text: "later".into(),
            },
        },
        user(5, "last", 0),
    ];
    let at = |id| {
        prefix(&entries, EntryId(id), Boundary::Prompt, |s| {
            s.replace("secret", "…")
        })
    };
    assert_eq!(at(1)?.text, "User · first\n\n");
    let steer = at(3)?;
    assert_eq!(
        steer.text,
        "User · first\n\nAgent · earlier\n\nUser · steer …\n\n"
    );
    assert!(steer.latest.is_empty());
    assert!(matches!(at(2), Err(Error::Missing)));
    assert!(matches!(at(6), Err(Error::Missing)));
    assert!(at(5)?.text.ends_with("User · last\n\n"));
    Ok(())
}

#[test]
fn attachment_only_and_guest_prompts_do_not_expose_private_content() -> Result<(), Error> {
    let mut entries = [user(1, "📎 private.file", 1), user(2, "more", 0)];
    let at = |entries: &[Entry], id| prefix(entries, EntryId(id), Boundary::Prompt, str::to_owned);
    let excerpt = at(&entries, 1)?;
    assert!(excerpt.text.contains("Attachments omitted"));
    assert!(!excerpt.text.contains("private"));
    if let EntryKind::User { guest, .. } = &mut entries[0].kind {
        *guest = Some(crate::Guest {
            name: "visitor".into(),
            tool: "share".into(),
        });
    }
    assert!(matches!(at(&entries, 1), Err(Error::Guest)));
    assert!(matches!(at(&entries, 2), Err(Error::Guest)));
    Ok(())
}

#[test]
fn reopened_prompt_selects_the_saved_entry_and_its_agent() -> Result<(), Box<dyn std::error::Error>>
{
    use crate::{
        Agent, SessionInfo,
        thread::{Thread, ThreadId, file::Writer},
    };
    let dir = tempfile::tempdir()?;
    let id = ThreadId::random();
    let mut thread = Thread::new(id, Agent::Claude);
    thread.switch(Agent::Codex, Some(EntryId(3)));
    let session: SessionInfo =
        serde_json::from_str(r#"{"id":"session","restored_entries":{"3":80}}"#)?;
    let saved = saved_id(&session, EntryId(80));
    assert_eq!(saved, EntryId(3));
    assert_eq!(agent_at(&thread, saved), Some(Agent::Claude));
    assert_eq!(
        agent_at(&thread, saved_id(&session, EntryId(81))),
        Some(Agent::Codex)
    );

    let mut writer = Writer::open(dir.path(), &id)?;
    writer.append(&[
        &user(1, "first", 0),
        &user(3, "chosen", 0),
        &user(4, "later", 0),
    ])?;
    let original = std::fs::read(writer.path())?;
    let context = load(dir.path(), id, saved, Boundary::Prompt, str::to_owned)?;
    assert_eq!(context.text, "User · first\n\nUser · chosen\n\n");
    assert_eq!(std::fs::read(writer.path())?, original);
    Ok(())
}

#[test]
fn a_long_prompt_keeps_its_end_within_the_quote_budget() -> Result<(), Error> {
    let prompt = user(3, &format!("{}chosen", "🍀\n".repeat(12000)), 0);
    let ctx = prefix(&[prompt], EntryId(3), Boundary::Prompt, str::to_owned)?;
    assert!(ctx.text.ends_with("chosen\n\n"));
    assert!(ctx.omitted > 0);
    assert!(quote(&ctx.text)?.len() <= MAX_QUOTE);
    Ok(())
}

#[test]
fn provider_compaction_never_reattributes_a_prompt() -> Result<(), serde_json::Error> {
    use crate::{
        Agent,
        thread::{MAX_SEGMENTS, Thread, ThreadId},
    };
    let mut thread = Thread::new(ThreadId::random(), Agent::Claude);
    for n in 1..=MAX_SEGMENTS + 1 {
        let agent = if n % 2 == 0 {
            Agent::Claude
        } else {
            Agent::Codex
        };
        thread.switch(agent, Some(EntryId(n as u64)));
        assert_eq!(agent_at(&thread, EntryId(n as u64 + 1)), Some(agent));
        if n < MAX_SEGMENTS {
            assert_eq!(agent_at(&thread, EntryId(1)), Some(Agent::Claude));
        } else {
            assert_eq!(agent_at(&thread, EntryId(1)), None);
        }
    }
    assert_eq!(agent_at(&thread, EntryId(2)), None);
    assert_eq!(agent_at(&thread, EntryId(3)), Some(Agent::Claude));
    let mut legacy = serde_json::to_value(&thread)?;
    assert!(
        legacy
            .as_object_mut()
            .and_then(|object| object.remove("attributed_after"))
            .is_some()
    );
    let restored = serde_json::from_value(legacy)?;
    assert_eq!(agent_at(&restored, EntryId(1)), None);
    Ok(())
}

#[test]
fn unmatched_provider_prompts_cannot_be_forked_or_quoted_after_rewrite()
-> Result<(), Box<dyn std::error::Error>> {
    use thread::{ThreadId, file::Writer};
    let dir = tempfile::tempdir()?;
    let id = ThreadId::random();
    let mut writer = Writer::open(dir.path(), &id)?;
    writer.append(&[&user(1, "original\n📎 file", 1)])?;
    writer.append_with_replay(
        &[&user(8, "original\nprivate payload", 0)],
        &[EntryId(8)].into(),
    )?;
    writer.append(&[&user(9, "next", 0)])?;
    writer.trim_to(10000)?;
    let fork = |n| load(dir.path(), id, EntryId(n), Boundary::Prompt, str::to_owned);
    assert!(matches!(fork(8), Err(Error::Unverified)));
    assert_eq!(fork(9)?.text, "User · original\n\nUser · next\n\n");
    Ok(())
}

#[test]
fn multiline_attachment_names_are_never_quoted() {
    for (text, files, expected) in [
        ("message\n📎 private\nname.md", 1, "message"),
        ("📎 private\r\nother", 1, ""),
        ("message\n📎 private\n📎 same\n📎 same", 2, "message"),
        ("bad label\nprivate", 1, ""),
    ] {
        assert_eq!(prompt_text(text, files), expected);
    }
}
