use super::*;
use crate::hub::chat::{ClientMessage, Command, Cursor, MAX_COMMANDS, ServerMessage, lock, mpsc};
use std::sync::Arc;

fn user(id: u64, text: &str, files: usize) -> Entry {
    Entry {
        id: EntryId(id),
        kind: EntryKind::User {
            text: text.into(),
            files,
            note: None,
            guest: None,
        },
    }
}

fn agent(id: u64) -> Entry {
    Entry {
        id: EntryId(id),
        kind: EntryKind::Agent { text: "ok".into() },
    }
}

fn connected() -> (Arc<Chat>, mpsc::Receiver<ClientMessage>, uuid::Uuid) {
    let chat = Chat::dummy_for_test("pane");
    let (writer, commands) = mpsc::sync_channel(MAX_COMMANDS);
    let cursor = Cursor::new_epoch();
    {
        let mut state = lock(&chat.state);
        state.set_writer(Some(writer));
        state.connected = true;
        state.confirm(cursor);
    }
    (chat, commands, cursor.epoch)
}

/// Answers each page asked for with the next of `pages`, and returns what
/// was asked before and the prompt found.
async fn ask(pages: Vec<(Vec<Entry>, bool)>) -> (Vec<u64>, Option<FirstPrompt>) {
    let (chat, commands, epoch) = connected();
    let asking = tokio::spawn({
        let chat: Arc<Chat> = chat.clone();
        async move { chat.first_prompt(epoch).await }
    });
    let mut asked = Vec::new();
    for (entries, has_more) in pages {
        let id = loop {
            tokio::task::yield_now().await;
            if let Ok(ClientMessage::Command {
                id,
                command: Command::LoadHistory { before, .. },
            }) = commands.try_recv()
            {
                asked.push(before.0);
                break id;
            }
        };
        assert!(chat.receive(
            ServerMessage::History {
                id,
                entries,
                has_more,
                trimmed: false,
            },
            &chat.all
        ));
    }
    let found = asking.await.expect("task").expect("answered");
    assert!(commands.try_recv().is_err(), "nothing more is asked");
    (asked, found)
}

#[tokio::test]
async fn the_oldest_entries_give_the_first_prompt_without_its_files() {
    let page = vec![
        agent(1),
        user(2, "Fix the widget\n\u{1f4ce} a.png", 1),
        agent(3),
        user(4, "Now test it", 0),
    ];
    let (asked, found) = ask(vec![(page, false)]).await;
    assert_eq!(asked, [16]);
    let found = found.expect("a prompt");
    assert_eq!(
        (found.id, found.text.as_str()),
        (EntryId(2), "Fix the widget")
    );
}

#[tokio::test]
async fn a_split_page_is_followed_to_the_start() {
    let (asked, found) = ask(vec![
        (vec![user(9, "later", 0), agent(10)], true),
        (vec![user(1, "first", 0), agent(2)], false),
    ])
    .await;
    assert_eq!(asked, [16, 9]);
    assert_eq!(found.expect("a prompt").text, "first");
}

#[tokio::test]
async fn a_chat_whose_start_is_out_of_reach_names_none() {
    // Older entries are claimed, but never come.
    let pages = (1..16)
        .rev()
        .map(|id| (vec![user(id, "later", 0)], true))
        .chain([(Vec::new(), true)])
        .collect();
    let (_, found) = ask(pages).await;
    assert_eq!(found, None, "a later prompt is not passed off as the first");
}

/// Answers as a program holding `entries` does, and returns the prompt found
/// and how many pages it took.
async fn search(entries: &[Entry], trimmed: bool) -> (usize, Option<FirstPrompt>) {
    let (chat, commands, epoch) = connected();
    let asking = tokio::spawn({
        let chat: Arc<Chat> = chat.clone();
        async move { chat.first_prompt(epoch).await }
    });
    let mut pages = 0;
    while !asking.is_finished() {
        tokio::task::yield_now().await;
        let Ok(ClientMessage::Command {
            id,
            command: Command::LoadHistory { before, limit },
        }) = commands.try_recv()
        else {
            continue;
        };
        pages += 1;
        let end = entries.partition_point(|entry| entry.id < before);
        let start = end.saturating_sub(limit as usize);
        assert!(chat.receive(
            ServerMessage::History {
                id,
                entries: entries[start..end].to_vec(),
                has_more: start > 0,
                trimmed: start == 0 && trimmed,
            },
            &chat.all
        ));
    }
    (pages, asking.await.expect("task").expect("answered"))
}

#[tokio::test]
async fn an_observed_chat_is_searched_wherever_its_ids_start() {
    // A log's ids are its byte offsets, spread out by 1,024.
    for start in [1024, 700 * 1024, 5_000_000_000] {
        let mut entries = vec![agent(start), user(start + 3 * 1024, "first", 0)];
        entries.extend((0..3_000).map(|n| match n % 10 {
            0 => user(start + (n + 1) * 900 * 1024, "later", 0),
            _ => agent(start + (n + 1) * 900 * 1024),
        }));
        let (pages, found) = search(&entries, false).await;
        assert_eq!(found.expect("a prompt").text, "first");
        assert!(pages <= 40, "{pages} pages from {start}");
        // The same entries as what is left of a longer log.
        assert_eq!(search(&entries, true).await.1, None);
    }
}

#[tokio::test]
async fn a_first_prompt_after_many_other_entries_is_found() {
    for gap in [1, 1024, 300 * 1024] {
        let mut entries: Vec<_> = (0..40).map(|n| agent(1024 + n * gap)).collect();
        entries.push(user(1024 + 40 * gap, "first", 0));
        entries.extend((41..400).map(|n| user(1024 + n * gap, "later", 0)));
        let (pages, found) = search(&entries, false).await;
        assert_eq!(found.expect("a prompt").text, "first", "{pages} pages");
    }
}

#[tokio::test]
async fn a_trimmed_chat_sheprd_runs_still_has_its_first_prompt() {
    let entries = [user(1, "first", 0), user(900, "later", 0)];
    let (pages, found) = search(&entries, true).await;
    assert_eq!(
        (pages, found.expect("a prompt").text.as_str()),
        (1, "first")
    );
}

#[tokio::test]
async fn a_chat_without_entries_ends_the_search() {
    let (pages, found) = search(&[], false).await;
    assert_eq!(found, None);
    assert!(pages <= 17, "{pages} pages");
}

#[test]
fn a_pasted_book_is_cut_between_characters() {
    let found = oldest(&[user(1, &"\u{1f4ce}".repeat(100_000), 0)]).expect("a prompt");
    assert!(found.text.len() <= MAX_TEXT + '…'.len_utf8());
    assert!(found.text.ends_with('…'));
}
