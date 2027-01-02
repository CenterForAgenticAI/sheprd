use super::*;
use crate::{
    SheprdWindow,
    chat::{Error, Route, Surface, Target, next_steps::Chip},
    sidebar::layout_tests::fixture_window,
};
use gpui::TestAppContext;
use sheprd_chat_protocol::{
    Cursor, EndpointId, Entry as ChatEntry, EntryId, EntryKind, ServerMessage, Status, Transcript,
    VERSION,
};

fn target() -> Target {
    Target {
        endpoint: EndpointId::random(),
        existing: None,
        pane_id: "w0:p1".into(),
        route: Route::Local,
        surface: Surface::Herdr,
    }
}

/// The window has an idle chat whose last reply suggests what to do next.
fn with_chat(view: &mut SheprdWindow) {
    view.chats
        .reconcile(vec![target()], std::time::Instant::now(), &mut |_, _, _| {
            Err(Error::Closed)
        });
    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Idle;
    transcript.entries = vec![ChatEntry {
        id: EntryId(1),
        kind: EntryKind::Agent {
            text: "Done.\n::next Commit".into(),
        },
    }];
    let session = &mut view.chats.pane_mut("w0:p1").unwrap().session;
    session
        .receive(ServerMessage::Welcome {
            agent: "Claude".into(),
            pane: None,
            version: VERSION,
        })
        .unwrap();
    session
        .receive(ServerMessage::Snapshot {
            cursor: Cursor::new_epoch(),
            transcript: Box::new(transcript),
        })
        .unwrap();
}

#[gpui::test]
fn only_what_went_out_is_recorded(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(fixture_window);
    view.update(cx, |view, _| {
        with_chat(view);
        let chat = view.chats.pane_mut("w0:p1").unwrap();
        let mut went = 0;
        let recorded = chat_actions(|| {
            // Unanswered commands fill the chat's queue, which then refuses.
            while send_chat(chat, ChatCommand::Cancel).is_ok() {
                went += 1;
            }
        });
        assert!(went > 0);
        assert_eq!(recorded.len(), went);
    });
}

#[gpui::test]
fn a_next_step_and_a_card_reply_are_prompts(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(fixture_window);
    let recorded = chat_actions(|| {
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                with_chat(view);
                let chip = Chip {
                    label: "Commit".into(),
                    text: "Commit".into(),
                    shortcut: None,
                    run: None,
                };
                view.send_chat_next_step("w0:p1", EntryId(1), &chip, window, cx);
                view.send_interaction_reply("w0:p1", "Blue", cx);
            });
        });
    });
    assert_eq!(recorded, ["prompt", "prompt"]);
}
