//! What a chat on another machine shows while a slow connection brings its
//! conversation and pictures: the step it is at and how much is here, also
//! between attempts.

use super::{overlay, *};
use crate::{
    SheprdWindow,
    chat::chats::{Stage, Step},
};
use gpui::{Entity, TestAppContext, VisualTestContext, px, size};
use sheprd_chat_protocol::{Author, Command, Image};
use sheprd_client::ConnectTarget;

fn remote() -> ConnectTarget {
    ConnectTarget::Ssh {
        target: "dev@studio".into(),
        session: "default".into(),
    }
}

fn stage(view: &Entity<SheprdWindow>, cx: &mut VisualTestContext) -> Option<Stage> {
    view.read_with(cx, |view, _| view.chats.pane("w1:p1")?.arrival.stage())
}

fn reaches(
    view: &Entity<SheprdWindow>,
    program: &Program,
    cx: &mut VisualTestContext,
    step: impl Fn(Step) -> bool,
) {
    wait_until(|| {
        overlay::poll(view, program, cx);
        stage(view, cx).is_some_and(|stage| step(stage.step))
    });
}

/// Sends `message` as far as half of it, and returns the rest.
fn send_half(stream: &mut Peer, message: &ServerMessage) -> Vec<u8> {
    let mut frame = Vec::new();
    write_frame(&mut frame, message).unwrap();
    let rest = frame.split_off(frame.len() / 2);
    stream.write_all(&frame).unwrap();
    rest
}

fn half_here(step: Step) -> bool {
    matches!(step, Step::Receiving { received, total } if (40..=50).contains(&(received * 100 / total)))
}

#[gpui::test]
fn a_slow_remote_chat_shows_each_step_until_its_conversation_is_here(cx: &mut TestAppContext) {
    let (view, _peer, cx) = overlay::open(cx, remote());
    cx.simulate_resize(size(px(1100.), px(900.)));
    let program = Program::new();
    overlay::poll(&view, &program, cx);
    let (first, _) = program.accept();
    reaches(&view, &program, cx, |step| step == Step::Reaching);
    assert!(cx.debug_bounds("chat-loading-step").is_some());
    assert!(cx.debug_bounds("chat-arrival-bar").is_none());

    // The first attempt fails: the chat still says what it does.
    drop(first);
    reaches(&view, &program, cx, |step| step == Step::Retrying);
    assert!(cx.debug_bounds("chat-loading").is_some());

    wait_until(|| {
        overlay::poll(&view, &program, cx);
        stage(&view, cx).is_some_and(|stage| stage.step == Step::Reaching)
    });
    let (mut stream, _) = program.accept();
    send(&mut stream, &welcome());
    reaches(&view, &program, cx, |step| step == Step::Waiting);

    let long = "A long conversation. ".repeat(6_000);
    let rest = send_half(&mut stream, &snapshot(cursor(1, 0), vec![agent(1, &long)]));
    reaches(&view, &program, cx, half_here);
    assert!(cx.debug_bounds("chat-arrival-bar").is_some());

    stream.write_all(&rest).unwrap();
    wait_until(|| {
        overlay::poll(&view, &program, cx);
        cx.debug_bounds("chat-view").is_some()
    });
    assert!(cx.debug_bounds("chat-loading").is_none());
    assert_eq!(stage(&view, cx), None);
}

#[gpui::test]
fn a_remote_chat_waiting_for_room_says_so(cx: &mut TestAppContext) {
    let (view, _peer, cx) = overlay::open(cx, remote());
    cx.simulate_resize(size(px(1100.), px(900.)));
    for _ in 0..2 {
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.poll_chats_with(&mut |_, _, _| Err(Error::NoSharedLogin), window, cx);
            });
            crate::sidebar::layout_tests::full_draw(window, cx).clear(cx);
        });
    }
    assert_eq!(stage(&view, cx).map(|stage| stage.step), Some(Step::Queued));
    assert!(cx.debug_bounds("chat-loading-step").is_some());
}

#[gpui::test]
fn a_local_chat_that_fails_goes_back_to_its_terminal(cx: &mut TestAppContext) {
    let (view, _peer, cx) = overlay::open(cx, ConnectTarget::Local);
    let program = Program::new();
    overlay::poll(&view, &program, cx);
    drop(program.accept());
    // Until it tries again, and while it does.
    let mut again = None;
    wait_until(|| {
        overlay::poll(&view, &program, cx);
        again = program.accepted.try_recv().ok();
        again.is_some()
    });
    overlay::poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-loading").is_none());
    assert_eq!(stage(&view, cx), None);
}

#[gpui::test]
fn a_slow_remote_picture_shows_how_much_of_it_is_here(cx: &mut TestAppContext) {
    let (view, _peer, cx) = overlay::open(cx, remote());
    cx.simulate_resize(size(px(1100.), px(900.)));
    let program = Program::new();
    // Bytes no other test has, so that no cache holds the picture. It never
    // finishes arriving, so none keeps it either.
    let data = base64::Engine::encode(
        &base64::engine::general_purpose::STANDARD,
        format!("slow {:?}", std::time::SystemTime::now()).repeat(4_000),
    );
    let image = Image::new("image/png", data).unwrap();
    let mut stream = overlay::attach_with(
        &view,
        &program,
        snapshot(
            cursor(1, 0),
            vec![Entry {
                id: EntryId(1),
                kind: EntryKind::Image {
                    author: Author::Agent,
                    image: image.to_lazy_ref().unwrap(),
                    caption: None,
                },
            }],
        ),
        cx,
    );
    // The look in the disk cache runs among the window's other background
    // work, which on a busy machine can outlast `wait_until`: frames are
    // counted here, not time.
    for _ in 0..10 {
        overlay::poll(&view, &program, cx);
        if cx.debug_bounds("chat-visual-arriving").is_some() {
            break;
        }
        cx.run_until_parked();
    }
    assert!(cx.debug_bounds("chat-visual-arriving").is_some());
    let (id, media_id) = loop {
        if let Some(ClientMessage::Command {
            id,
            command: Command::LoadMedia { id: media_id },
        }) = read(&mut stream)
        {
            break (id, media_id);
        }
    };
    send_half(
        &mut stream,
        &ServerMessage::Media {
            id,
            media_id,
            image: Some(image),
        },
    );
    reaches(&view, &program, cx, half_here);
    assert!(cx.debug_bounds("chat-arrival-bar").is_some());
}
