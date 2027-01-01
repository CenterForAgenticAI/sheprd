use super::*;
use sheprd_chat_protocol::{Entry, EntryId, SessionInfo};

#[test]
fn every_chat_agent_survives_a_restart_without_any_native_importer()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("db/traces.sqlite3");
    let cwd = dir.path().join("project");
    let mut store = Store::open(&path)?;
    for (i, &agent) in Agent::ALL.iter().enumerate() {
        let mut t = Transcript::new(agent.display_name());
        t.session = Some(SessionInfo {
            id: format!("session-{i}"),
            title: Some("Deploy".into()),
            cwd: Some(cwd.to_string_lossy().into_owned()),
            can_steer: false,
            continued: None,
            restored_entries: Default::default(),
        });
        t.entries.push(Entry {
            id: EntryId(1),
            kind: EntryKind::Agent {
                text: "Recovered lighthouse".into(),
            },
        });
        ChatClose::capture(&t)
            .ok_or("missing chat capture")?
            .prepare(&Redactor::new(None), i as i64)
            .close(&mut store)?;
    }
    drop(store);
    let store = Store::open_read_only(&path)?.ok_or("missing chat database")?;
    let roots = [cwd];
    for closed in [false, true] {
        let chats = store.conversations(Some(&roots), "lighth", None, closed, 200)?;
        assert_eq!(chats.len(), Agent::ALL.len());
        for (i, chat) in chats.iter().rev().enumerate() {
            assert_eq!(chat.agent, Agent::ALL[i]);
            assert_eq!(chat.closed_at, closed.then_some(i as i64));
            assert!(
                chat.snippet
                    .as_deref()
                    .is_some_and(|snippet| snippet.contains("lighthouse"))
            );
            let selected = store
                .conversation(&chat.id, &roots)?
                .ok_or("missing conversation")?;
            assert_eq!(selected.agent, chat.agent);
            assert_eq!(store.conversation_messages(&selected)?.0.len(), 1);
            assert!(
                store
                    .conversation(&chat.id, &[dir.path().join("other")])?
                    .is_none()
            );
            let named = store.conversations(None, "", Some(&chat.session), false, MAX_LIMIT)?;
            assert_eq!(named.len(), 1);
            assert_eq!(named[0].agent, chat.agent);
        }
    }
    Ok(())
}

#[test]
fn local_and_imported_sessions_merge_without_leaking_private_text()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let cwd = dir.path().to_str().ok_or("non-UTF-8 project path")?;
    let mut store = Store::in_memory()?;
    let redactor = Redactor::new(None);
    let entries = [
        Entry {
            id: EntryId(1),
            kind: EntryKind::User {
                text: "api_key = hiddenvalue".into(),
                files: 0,
                guest: None,
                note: None,
            },
        },
        Entry {
            id: EntryId(2),
            kind: EntryKind::User {
                text: "Check the diagram\nattached here\n/private/attachmentname\n📎 otherfile.png"
                    .into(),
                files: 2,
                guest: None,
                note: Some("privatenote".into()),
            },
        },
        Entry {
            id: EntryId(3),
            kind: EntryKind::Agent {
                text: "Woodpecker".into(),
            },
        },
    ];
    for at in [40, 60, 20] {
        ChatClose::from_entries(
            Agent::Antigravity,
            "both",
            Some(cwd),
            Some("Bike"),
            &entries,
        )
        .prepare(&redactor, at)
        .close(&mut store)?;
    }
    for closed in [false, true] {
        let found = store.conversations(None, "attached", None, closed, 10)?;
        assert_eq!(found.len(), 1);
        let snippet = found[0].snippet.as_deref().ok_or("missing snippet")?;
        assert!(snippet.contains("Check the diagram\nattached here"));
    }
    for query in ["hiddenvalue", "attachmentname", "otherfile", "privatenote"] {
        assert!(
            store
                .conversations(None, query, None, false, 10)?
                .is_empty()
        );
    }
    store
        .connection
        .execute_batch("INSERT INTO hosts VALUES ('local','home','linux','local',1)")?;
    store.connection.execute(
        "INSERT INTO sessions(session_id,host_id,agent,native_id,user,cwd)
        VALUES ('log','local','agy','both','me',?1)",
        [cwd],
    )?;
    for closed in [true, false] {
        let rows = store.conversations(None, "", None, closed, 10)?;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "log");
        assert_eq!(rows[0].closed_at, closed.then_some(60));
        let unique = store.conversations(None, "woodpecker", None, closed, 10)?;
        assert_eq!(unique.len(), 1);
        assert_eq!(unique[0].agent, Agent::Antigravity);
    }
    Ok(())
}
