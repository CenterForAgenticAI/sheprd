//! The outline of a long chat: every prompt on the timeline while only the
//! newest entries are loaded, and a tick paging back to its prompt.

use super::{
    overlay::{attach_with, open, poll},
    *,
};
use crate::{
    SheprdWindow,
    chat::session::{HistoryState, Session},
    sidebar::hosted::Action,
};
use gpui::{Entity, ListOffset, TestAppContext, VisualTestContext, px};
use serde_json::Value;
use sheprd_chat_protocol::{Command, CommandId, OutlineGap, OutlineTurn, Rejection};
use sheprd_client::ConnectTarget;

const PANE: &str = "w1:p1";

fn user(id: u64, text: &str) -> Entry {
    Entry {
        id: EntryId(id),
        kind: EntryKind::User {
            guest: None,
            files: 0,
            note: None,
            text: text.into(),
        },
    }
}

fn older(id: u64) -> OutlineTurn {
    OutlineTurn {
        personal: Some(true),
        id: EntryId(id),
        label: format!("prompt {id}"),
        summary: format!("reply {id}"),
    }
}

fn truncated(at: Cursor, entries: Vec<Entry>) -> ServerMessage {
    let mut message = snapshot(at, entries);
    if let ServerMessage::Snapshot { transcript, .. } = &mut message {
        transcript.truncated = true;
    }
    message
}

fn asked(message: Option<ClientMessage>) -> (CommandId, EntryId) {
    match message {
        Some(ClientMessage::Command {
            id,
            command: Command::LoadOutline { before },
        }) => (id, before),
        other => panic!("expected LoadOutline, got {other:?}"),
    }
}

fn ids(session: &Session) -> Vec<u64> {
    session.older_prompts().map(|turn| turn.id.0).collect()
}

#[test]
fn a_session_keeps_the_prompts_truncation_drops_and_asks_again_after_a_new_epoch() {
    let mut session = Session::default();
    session.begin();
    session.receive(welcome()).unwrap();
    session
        .receive(truncated(
            cursor(1, 5),
            vec![user(10, "ten"), agent(11, "yes"), user(12, "twelve")],
        ))
        .unwrap();
    assert!(!session.prompts_known());
    let (id, before) = asked(session.request_outline());
    assert_eq!(before, EntryId(10));
    assert!(session.request_outline().is_none(), "asked once");

    // The live window moves on before the answer, which still leaves no gap.
    session
        .receive(change(
            Change::Truncate {
                before: EntryId(12),
            },
            cursor(1, 6),
        ))
        .unwrap();
    session
        .receive(ServerMessage::Outline {
            id,
            turns: vec![older(1), older(5)],
            gap: None,
        })
        .unwrap();
    session
        .receive(ServerMessage::Ack { id, rejected: None })
        .unwrap();
    assert_eq!(ids(&session), [1, 5, 10]);
    assert!(session.prompts_known());

    session
        .receive(truncated(cursor(2, 0), vec![user(40, "other")]))
        .unwrap();
    assert_eq!(ids(&session), [0; 0]);
    assert_eq!(asked(session.request_outline()).1, EntryId(40));
}

#[test]
fn an_older_program_refuses_quietly_and_a_lost_request_is_made_again() {
    let mut session = Session::default();
    session.begin();
    session.receive(welcome()).unwrap();
    session
        .receive(truncated(cursor(1, 5), vec![user(10, "ten")]))
        .unwrap();
    let (first, _) = asked(session.request_outline());
    session.lost(&Error::Closed);
    assert!(session.request_outline().is_none(), "not connected");
    session.begin();
    session.receive(welcome()).unwrap();
    let (id, _) = asked(session.request_outline());
    assert_ne!(id, first);
    session
        .receive(ServerMessage::Ack {
            id,
            rejected: Some(Rejection::Unsupported),
        })
        .unwrap();
    assert_eq!(session.rejection(), None);
    assert!(session.request_outline().is_none());
    assert!(!session.prompts_known());
}

fn turns(view: &Entity<SheprdWindow>, cx: &mut VisualTestContext) -> Value {
    view.read_with(cx, |view, _| view.hosted_chat_turns())
}

fn redraw(view: &Entity<SheprdWindow>, cx: &mut VisualTestContext) {
    view.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
}

/// A chat with entries 100 to 139 loaded and three prompts before them.
fn outlined(
    view: &Entity<SheprdWindow>,
    program: &Program,
    gap: Option<OutlineGap>,
    cx: &mut VisualTestContext,
) -> Peer {
    outlined_with(
        view,
        program,
        gap,
        Some("prompt 1, and all the rest of it"),
        cx,
    )
}

fn send_first(stream: &mut Peer, id: CommandId, text: &str) {
    send(
        stream,
        &ServerMessage::History {
            id,
            entries: vec![user(1, text)],
            has_more: false,
            trimmed: false,
        },
    );
    send(stream, &ServerMessage::Ack { id, rejected: None });
}

/// [`outlined`], whose first prompt is `first`, or not yet answered.
fn outlined_with(
    view: &Entity<SheprdWindow>,
    program: &Program,
    gap: Option<OutlineGap>,
    first: Option<&str>,
    cx: &mut VisualTestContext,
) -> Peer {
    view.update(cx, |view, _| {
        view.hosted = true;
        view.config.features.moonframe_tools = true;
        view.config.chat.max_width = 400;
    });
    let mut entries = vec![user(100, "newest")];
    entries.extend((101..140).map(|id| agent(id, "Some of the reply.")));
    let mut stream = attach_with(view, program, truncated(cursor(1, 0), entries), cx);
    poll(view, program, cx);
    let (id, before) = asked(read(&mut stream));
    assert_eq!(before, EntryId(100));
    send(
        &mut stream,
        &ServerMessage::Outline {
            id,
            turns: vec![older(1), older(20), older(60)],
            gap,
        },
    );
    send(&mut stream, &ServerMessage::Ack { id, rejected: None });
    wait_until(|| {
        poll(view, program, cx);
        view.read_with(cx, |view, _| {
            view.chats.pane(PANE).unwrap().session.prompts_known()
        })
    });
    poll(view, program, cx);
    let Some(first) = first else { return stream };
    // Named by the outline, the first prompt is asked for on its own.
    let (id, before) = page_asked(&mut stream);
    assert_eq!(before, EntryId(2));
    send_first(&mut stream, id, first);
    wait_until(|| {
        poll(view, program, cx);
        redraw(view, cx);
        turns(view, cx)["entries"]
            .as_array()
            .is_some_and(|entries| entries.len() == 4 + usize::from(gap.is_some()))
    });
    stream
}

fn click(view: &Entity<SheprdWindow>, entry: u64, cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.hosted_action(
                Action::ChatTurn {
                    pane: PANE.into(),
                    entry,
                },
                window,
                cx,
            );
        });
    });
    redraw(view, cx);
}

fn page_asked(stream: &mut Peer) -> (CommandId, EntryId) {
    match read(stream) {
        Some(ClientMessage::Command {
            id,
            command: Command::LoadHistory { before, .. },
        }) => (id, before),
        other => panic!("expected LoadHistory, got {other:?}"),
    }
}

fn page(stream: &mut Peer, id: CommandId, from: u64, to: u64) {
    let entries = (from..to)
        .map(|id| match id {
            1 | 20 | 60 => user(id, &format!("prompt {id}")),
            _ => agent(id, "Some of the reply."),
        })
        .collect();
    send(
        stream,
        &ServerMessage::History {
            id,
            entries,
            has_more: from > 1,
            trimmed: false,
        },
    );
    send(stream, &ServerMessage::Ack { id, rejected: None });
}

#[gpui::test]
fn the_timeline_shows_every_prompt_and_a_tick_pages_back_to_one(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut stream = outlined(&view, &program, None, cx);
    let shown = turns(&view, cx);
    assert_eq!(shown["entries"][0]["label"], "1/4");
    assert_eq!(shown["entries"][0]["summary"], "prompt 1");
    assert_eq!(shown["entries"][3]["label"], "4/4");
    assert_eq!(shown["entries"][3]["summary"], "newest");
    assert_eq!(shown["selected"], "100");

    // At once: the tick is marked, and the header says it is loading.
    click(&view, 20, cx);
    assert_eq!(turns(&view, cx)["selected"], "20");
    assert!(cx.debug_bounds("chat-history-loading").is_some());
    let (id, before) = page_asked(&mut stream);
    assert_eq!(before, EntryId(100));
    page(&mut stream, id, 50, 100);

    // The prompt is further back still: the next page is asked for.
    wait_until(|| {
        poll(&view, &program, cx);
        view.read_with(cx, |view, _| {
            view.chats.pane(PANE).unwrap().session.transcript().entries[0].id == EntryId(50)
        })
    });
    let (id, before) = page_asked(&mut stream);
    assert_eq!(before, EntryId(50));
    assert_eq!(turns(&view, cx)["selected"], "20");
    page(&mut stream, id, 1, 50);
    wait_until(|| {
        poll(&view, &program, cx);
        view.read_with(cx, |view, _| {
            view.chats.pane(PANE).unwrap().session.history_state() == HistoryState::Complete
        })
    });
    redraw(&view, cx);
    let top = view.read_with(cx, |view, _| {
        let pane = view.chats.pane(PANE).unwrap();
        assert_eq!(pane.seeking(), None);
        pane.list.logical_scroll_top().item_ix
    });
    assert_eq!(top, 19, "entry 20 is at the top");
    let shown = turns(&view, cx);
    assert_eq!(shown["selected"], "20");
    assert_eq!(shown["entries"].as_array().unwrap().len(), 4);
}

#[gpui::test]
fn scrolling_away_gives_up_paging_back(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut stream = outlined(&view, &program, None, cx);
    click(&view, 1, cx);
    let (id, _) = page_asked(&mut stream);
    view.update(cx, |view, _| {
        let pane = view.chats.pane_mut(PANE).unwrap();
        pane.glide.user_scrolled();
        pane.list.scroll_to(ListOffset {
            item_ix: 5,
            offset_in_item: px(0.),
        });
    });
    page(&mut stream, id, 50, 100);
    wait_until(|| {
        poll(&view, &program, cx);
        view.read_with(cx, |view, _| {
            view.chats.pane(PANE).unwrap().session.transcript().entries[0].id == EntryId(50)
        })
    });
    view.read_with(cx, |view, _| {
        let pane = view.chats.pane(PANE).unwrap();
        assert_eq!(pane.seeking(), None);
        // Still on the entry that was the sixth.
        assert_eq!(pane.list.logical_scroll_top().item_ix, 55);
    });
}

#[gpui::test]
fn the_marker_of_deleted_prompts_counts_them_and_goes_to_the_next_one(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let gap = OutlineGap {
        after: EntryId(1),
        deleted: Some(6),
        unnamed: 0,
    };
    let mut stream = outlined(&view, &program, Some(gap), cx);
    let shown = turns(&view, cx);
    assert_eq!(shown["entries"][0]["label"], "1/10");
    assert_eq!(shown["entries"][0]["summary"], "prompt 1");
    assert_eq!(shown["entries"][1]["id"], "2");
    assert!(shown["entries"][1]["day"].is_string());
    assert!(shown["entries"][1]["summary"].is_string());
    assert_eq!(shown["entries"][2]["label"], "8/10");
    assert_eq!(shown["entries"][2]["summary"], "prompt 20");
    assert_eq!(shown["entries"][4]["label"], "10/10");
    assert_eq!(shown["entries"][4]["summary"], "newest");

    // Nothing is left to show there: the first prompt after it is.
    click(&view, 2, cx);
    assert_eq!(turns(&view, cx)["selected"], "20");
    page_asked(&mut stream);
}

#[gpui::test]
fn prompts_the_outline_did_not_name_count_once_when_paged_back(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    // Prompts 10 and 12 are past the outline's cap, and two were deleted.
    let gap = OutlineGap {
        after: EntryId(1),
        deleted: Some(2),
        unnamed: 2,
    };
    let mut stream = outlined(&view, &program, Some(gap), cx);
    assert_eq!(turns(&view, cx)["total"], 8);

    click(&view, 1, cx);
    for (from, to, hidden) in [(11, 100, 3), (1, 11, 2)] {
        let (id, _) = page_asked(&mut stream);
        let entries = (from..to)
            .filter(|id| !(2..5).contains(id))
            .map(|id| match id {
                1 | 10 | 12 | 20 | 60 => user(id, "a prompt"),
                _ => agent(id, "Some of the reply."),
            })
            .collect();
        send(
            &mut stream,
            &ServerMessage::History {
                id,
                entries,
                has_more: from > 1,
                trimmed: false,
            },
        );
        wait_until(|| {
            poll(&view, &program, cx);
            view.read_with(cx, |view, _| {
                view.chats.pane(PANE).unwrap().session.transcript().entries[0].id == EntryId(from)
            })
        });
        redraw(&view, cx);
        let shown = turns(&view, cx);
        assert_eq!(shown["total"], 8, "after the page from {from}");
        let label = shown["entries"][1]["label"].as_str().unwrap();
        assert!(label.contains(&hidden.to_string()), "{label}");
    }
}

#[gpui::test]
fn a_click_on_a_loaded_prompt_gives_up_an_earlier_jump(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut stream = outlined(&view, &program, None, cx);
    click(&view, 1, cx);
    let (id, _) = page_asked(&mut stream);
    // The first row, where the jump holds the list too.
    click(&view, 100, cx);
    assert_eq!(turns(&view, cx)["selected"], "100");
    page(&mut stream, id, 50, 100);
    wait_until(|| {
        poll(&view, &program, cx);
        view.read_with(cx, |view, _| {
            view.chats.pane(PANE).unwrap().session.transcript().entries[0].id == EntryId(50)
        })
    });
    view.read_with(cx, |view, _| {
        let pane = view.chats.pane(PANE).unwrap();
        assert_eq!(pane.seeking(), None);
        assert_eq!(
            pane.list.logical_scroll_top().item_ix,
            50,
            "still on the prompt clicked last"
        );
    });
}

#[gpui::test]
fn a_jump_opens_the_fold_that_paging_back_brings_over_its_prompt(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut stream = outlined(&view, &program, None, cx);
    // The loaded entries hold only the brought conversation's last prompt,
    // with nothing before it to fold.
    let info = sheprd_chat_protocol::SessionInfo {
        restored_entries: Default::default(),
        can_steer: false,
        continued: Some(EntryId(105)),
        cwd: None,
        id: "s1".into(),
        title: None,
    };
    send(
        &mut stream,
        &change(
            Change::Session {
                session: Some(info),
            },
            cursor(1, 1),
        ),
    );
    wait_until(|| {
        poll(&view, &program, cx);
        view.read_with(cx, |view, _| {
            let pane = view.chats.pane(PANE).unwrap();
            pane.session.transcript().session.is_some()
        })
    });
    view.read_with(cx, |view, _| {
        assert!(view.chats.pane(PANE).unwrap().earlier().is_none());
    });

    click(&view, 20, cx);
    let (id, _) = page_asked(&mut stream);
    page(&mut stream, id, 50, 100);
    // The fold is open on the way too, so its rows and the header show.
    let (id, _) = page_asked_polling(&view, &program, &mut stream, cx);
    view.read_with(cx, |view, _| {
        assert!(view.chats.pane(PANE).unwrap().earlier().unwrap().open);
    });
    page(&mut stream, id, 1, 50);
    wait_until(|| {
        poll(&view, &program, cx);
        view.read_with(cx, |view, _| {
            view.chats.pane(PANE).unwrap().seeking().is_none()
        })
    });
    redraw(&view, cx);
    view.read_with(cx, |view, _| {
        let pane = view.chats.pane(PANE).unwrap();
        assert!(!pane.earlier().unwrap().hides(19));
        assert_eq!(pane.list.logical_scroll_top().item_ix, 19);
    });
    assert_eq!(turns(&view, cx)["selected"], "20");
}

/// The next page asked for, once the view took in the one before.
fn page_asked_polling(
    view: &Entity<SheprdWindow>,
    program: &Program,
    stream: &mut Peer,
    cx: &mut VisualTestContext,
) -> (CommandId, EntryId) {
    let first =
        |view: &SheprdWindow| view.chats.pane(PANE).unwrap().session.transcript().entries[0].id;
    let before = view.read_with(cx, |view, _| first(view));
    wait_until(|| {
        poll(view, program, cx);
        view.read_with(cx, |view, _| first(view) != before)
    });
    page_asked(stream)
}

fn first(session: &Session) -> Option<(u64, String)> {
    use crate::chat::session::first_prompt::FirstPrompt;
    session.first_prompt().map(|first| match first {
        FirstPrompt::Named(turn) => (turn.id.0, turn.label.clone()),
        FirstPrompt::Entry(entry) => match &entry.kind {
            EntryKind::User { text, .. } => (entry.id.0, text.clone()),
            other => panic!("expected a prompt, got {other:?}"),
        },
    })
}

#[test]
fn a_whole_conversation_starts_with_its_first_loaded_prompt() {
    let mut session = Session::default();
    session.begin();
    session.receive(welcome()).unwrap();
    session
        .receive(snapshot(
            cursor(1, 0),
            vec![agent(1, "hello"), user(2, "two"), user(3, "three")],
        ))
        .unwrap();
    assert_eq!(first(&session), Some((2, "two".into())));
    assert!(session.request_first_prompt().is_none());
}

#[test]
fn a_long_conversation_names_its_first_prompt_then_fetches_it_alone() {
    let mut session = Session::default();
    session.begin();
    session.receive(welcome()).unwrap();
    session
        .receive(truncated(cursor(1, 5), vec![user(10, "ten")]))
        .unwrap();
    // The oldest prompt held is not passed off as the first.
    assert_eq!(first(&session), None);
    assert!(session.request_first_prompt().is_none());
    let (id, _) = asked(session.request_outline());
    session
        .receive(ServerMessage::Outline {
            id,
            turns: vec![older(1), older(5)],
            gap: None,
        })
        .unwrap();
    assert_eq!(first(&session), Some((1, "prompt 1".into())));

    let Some(ClientMessage::Command {
        id,
        command: Command::LoadHistory { before, limit },
    }) = session.request_first_prompt()
    else {
        panic!("expected LoadHistory");
    };
    assert_eq!((before, limit), (EntryId(2), 1));
    assert!(session.request_first_prompt().is_none(), "asked once");
    session
        .receive(ServerMessage::History {
            id,
            entries: vec![user(1, "prompt 1, whole")],
            has_more: false,
            trimmed: true,
        })
        .unwrap();
    session
        .receive(ServerMessage::Ack { id, rejected: None })
        .unwrap();
    assert_eq!(first(&session), Some((1, "prompt 1, whole".into())));
    // It is not joined to the entries held, which can still page back.
    assert_eq!(session.transcript().entries.len(), 1);
    assert_eq!(session.history_state(), HistoryState::Available);
}

#[test]
fn a_first_prompt_refused_or_answered_with_another_entry_keeps_its_name() {
    for refuse in [true, false] {
        let mut session = Session::default();
        session.begin();
        session.receive(welcome()).unwrap();
        session
            .receive(truncated(cursor(1, 5), vec![user(10, "ten")]))
            .unwrap();
        let (id, _) = asked(session.request_outline());
        session
            .receive(ServerMessage::Outline {
                id,
                turns: vec![older(1)],
                gap: None,
            })
            .unwrap();
        let Some(ClientMessage::Command { id, .. }) = session.request_first_prompt() else {
            panic!("expected a request");
        };
        let answer = if refuse {
            ServerMessage::Ack {
                id,
                rejected: Some(Rejection::Unsupported),
            }
        } else {
            ServerMessage::History {
                id,
                entries: vec![agent(1, "not a prompt")],
                has_more: false,
                trimmed: false,
            }
        };
        session.receive(answer).unwrap();
        assert_eq!(first(&session), Some((1, "prompt 1".into())));
        assert!(session.request_first_prompt().is_none());
        assert_eq!(session.rejection(), None);
    }
}

#[gpui::test]
fn the_pin_names_the_first_prompt_and_a_click_pages_back_to_it(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut stream = outlined(&view, &program, None, cx);
    let strip = cx.debug_bounds("chat-first-prompt").unwrap();
    let pin = cx.debug_bounds("chat-pinned").unwrap();
    let text = cx.debug_bounds("chat-pinned-text").unwrap();
    assert_eq!(strip.size.width, pin.size.width);
    assert_eq!(strip.top(), pin.top());
    assert!(strip.bottom() <= text.top(), "over the pinned prompt");

    cx.simulate_click(strip.center(), gpui::Modifiers::default());
    redraw(&view, cx);
    let (_, before) = page_asked(&mut stream);
    assert_eq!(before, EntryId(100));
    view.read_with(cx, |view, _| {
        assert_eq!(view.chats.pane(PANE).unwrap().seeking(), Some(EntryId(1)));
    });
}

#[gpui::test]
fn go_to_chat_pages_back_to_a_reply_and_keeps_the_card_of_a_lost_one(cx: &mut TestAppContext) {
    use crate::agent_interactions::{
        EntryModalState, EscalationLevel, InteractionStore, SourceKey, UpsertInteraction,
        parse::{BlockDirective, parse_block},
    };
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut stream = outlined(&view, &program, None, cx);
    let go = |entry: u64, cx: &mut VisualTestContext| {
        cx.update(|window, cx| {
            let window_id = window.window_handle().window_id();
            let store = InteractionStore::global(cx);
            let item = store.update(cx, |store, _| {
                store.upsert(UpsertInteraction {
                    source: SourceKey {
                        window_id: Some(window_id),
                        endpoint_id: None,
                        pane_id: Some(PANE.into()),
                    },
                    agent_label: "Claude".into(),
                    workspace_label: "api".into(),
                    workspace_root: None,
                    entry_id: Some(EntryId(entry)),
                    source_revision: None,
                    directive_index: None,
                    parsed: parse_block(BlockDirective::Runbook, "Rotate", "- [ ] you: rotate"),
                    display_level: EscalationLevel::WindowModal,
                    manual_open: false,
                    now: Instant::now(),
                    volume: 0,
                });
                store.for_window(window_id, Instant::now())[0].clone()
            });
            view.update(cx, |view, cx| view.go_to_interaction(&item, window, cx));
            store
                .read(cx)
                .entry_modal_state(PANE, EntryId(entry), false)
        })
    };

    // The outline names prompts alone, and this is a reply.
    assert!(matches!(go(55, cx), EntryModalState::InlineOnly(_)));
    let (id, before) = page_asked(&mut stream);
    assert_eq!(before, EntryId(100));
    page(&mut stream, id, 1, 100);
    wait_until(|| {
        poll(&view, &program, cx);
        view.read_with(cx, |view, _| {
            view.chats.pane(PANE).unwrap().session.history_state() == HistoryState::Complete
        })
    });
    view.read_with(cx, |view, _| {
        let pane = view.chats.pane(PANE).unwrap();
        let top = pane.list.logical_scroll_top().item_ix;
        assert_eq!(pane.session.transcript().entries[top].id, EntryId(55));
        assert_eq!(pane.seeking(), None);
    });

    // Nothing older can be loaded, so no message could hold this card.
    assert!(matches!(go(0, cx), EntryModalState::Open(_)));
}

#[gpui::test]
fn the_first_prompts_card_copies_all_of_it_once_it_is_here(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let text = format!("Fix it\n{}", "all of it ".repeat(4_000));
    let mut stream = outlined_with(&view, &program, None, None, cx);
    let (id, _) = page_asked(&mut stream);
    let strip = cx.debug_bounds("chat-first-prompt").unwrap();
    cx.simulate_mouse_move(strip.center(), None, gpui::Modifiers::default());
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    redraw(&view, cx);
    assert!(cx.debug_bounds("chat-first-prompt-card").is_some());
    assert!(
        cx.debug_bounds("chat-first-prompt-copy").is_none(),
        "only its first words are known"
    );

    send_first(&mut stream, id, &text);
    wait_until(|| {
        poll(&view, &program, cx);
        view.read_with(cx, |view, _| {
            first(&view.chats.pane(PANE).unwrap().session).is_some_and(|(_, held)| held == text)
        })
    });
    redraw(&view, cx);
    let copy = cx.debug_bounds("chat-first-prompt-copy").unwrap();
    cx.simulate_click(copy.center(), gpui::Modifiers::default());
    assert_eq!(
        cx.update(|_, cx| cx.read_from_clipboard().unwrap().text().unwrap()),
        text.trim(),
    );
}
