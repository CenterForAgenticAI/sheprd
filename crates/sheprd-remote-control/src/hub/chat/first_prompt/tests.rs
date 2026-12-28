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

/// Answers each page asked for with the next of `pages`, and returns what
/// was asked before and the prompt found.
async fn ask(pages: Vec<(Vec<Entry>, bool)>) -> (Vec<u64>, Option<FirstPrompt>) {
    let chat = Chat::dummy_for_test("pane");
    let (writer, commands) = mpsc::sync_channel(MAX_COMMANDS);
    let cursor = Cursor::new_epoch();
    {
        let mut state = lock(&chat.state);
        state.set_writer(Some(writer));
        state.connected = true;
        state.confirm(cursor);
    }
    let asking = tokio::spawn({
        let chat: Arc<Chat> = chat.clone();
        async move { chat.first_prompt(cursor.epoch).await }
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
    let (_, found) = ask(vec![(Vec::new(), false)]).await;
    assert_eq!(found, None);
    let pages = (0..MAX_PAGES as u64)
        .map(|page| (vec![user(15 - page, "later", 0)], true))
        .collect();
    let (_, found) = ask(pages).await;
    assert_eq!(found, None, "a later prompt is not passed off as the first");
}

#[test]
fn a_pasted_book_is_cut_between_characters() {
    let found = oldest(&[user(1, &"\u{1f4ce}".repeat(100_000), 0)]).expect("a prompt");
    assert!(found.text.len() <= MAX_TEXT + '…'.len_utf8());
    assert!(found.text.ends_with('…'));
}
