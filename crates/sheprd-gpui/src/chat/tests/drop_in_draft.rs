//! Files dropped between the words of a draft: a caret follows the drag, the
//! drop names the file there, and the name keeps to its file afterwards.

use super::{
    overlay::{attach_with, open, poll},
    *,
};
use crate::{multiline_input::MultilineInput, upload_chips::Upload};
use gpui::{
    Entity, ExternalPaths, FileDropEvent, Modifiers, Pixels, Point, TestAppContext,
    VisualTestContext, point, px,
};
use sheprd_chat_protocol::{Attachment, Command, MAX_ATTACHMENTS};
use sheprd_client::ConnectTarget;
use std::path::PathBuf;

const DRAFT: &str = "Use sunrise by day.";

fn idle() -> ServerMessage {
    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Idle;
    transcript.entries = vec![agent(1, "Hi.")];
    ServerMessage::Snapshot {
        cursor: cursor(1, 0),
        transcript: Box::new(transcript),
    }
}

fn composer(view: &Entity<crate::SheprdWindow>, cx: &VisualTestContext) -> Entity<MultilineInput> {
    view.read_with(cx, |view, _| {
        view.chats.panes().next().unwrap().composer.clone().unwrap()
    })
}

fn write(view: &Entity<crate::SheprdWindow>, text: &str, cx: &mut VisualTestContext) {
    let input = composer(view, cx);
    input.update(cx, |input, cx| input.set_text_at(text, text.len(), cx));
    cx.run_until_parked();
}

fn draft(view: &Entity<crate::SheprdWindow>, cx: &VisualTestContext) -> String {
    composer(view, cx).read_with(cx, |input, _| input.text().to_owned())
}

/// Where the first `x` in the field gives the offset `at`, on its first row.
fn over(view: &Entity<crate::SheprdWindow>, at: usize, cx: &VisualTestContext) -> Point<Pixels> {
    composer(view, cx).read_with(cx, |input, _| input.point_of(at))
}

fn drop_at(position: Point<Pixels>, paths: &[&str], cx: &mut VisualTestContext) {
    cx.simulate_event(FileDropEvent::Entered {
        position,
        paths: ExternalPaths(paths.iter().map(PathBuf::from).collect()),
    });
    cx.simulate_event(FileDropEvent::Submit { position });
    cx.run_until_parked();
}

fn attached(view: &Entity<crate::SheprdWindow>, cx: &VisualTestContext) -> Vec<PathBuf> {
    view.read_with(cx, |view, _| {
        view.chats.panes().next().unwrap().attachments.clone()
    })
}

#[gpui::test]
fn a_file_dropped_between_words_is_named_there_and_sent(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut stream = attach_with(&view, &program, idle(), cx);
    write(&view, DRAFT, cx);
    drop_at(over(&view, 12, cx), &["/work/Sunrise.png"], cx);
    assert_eq!(draft(&view, cx), "Use sunrise [Sunrise.png] by day.");
    assert_eq!(attached(&view, cx), [PathBuf::from("/work/Sunrise.png")]);
    poll(&view, &program, cx);
    let send = cx.debug_bounds("chat-send").unwrap();
    cx.simulate_click(send.center(), Modifiers::default());
    match read(&mut stream) {
        Some(ClientMessage::Command {
            command: Command::Prompt {
                text, attachments, ..
            },
            ..
        }) => {
            assert_eq!(text, "Use sunrise [Sunrise.png] by day.");
            assert_eq!(
                attachments,
                [Attachment {
                    path: "/work/Sunrise.png".into()
                }]
            );
        }
        other => panic!("a prompt, got {other:?}"),
    }
}

#[gpui::test]
fn a_file_dropped_off_the_draft_only_attaches(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach_with(&view, &program, idle(), cx);
    write(&view, DRAFT, cx);
    let above = cx.debug_bounds("chat-view").unwrap().origin + point(px(40.), px(40.));
    drop_at(above, &["/work/Sunrise.png"], cx);
    assert_eq!(draft(&view, cx), DRAFT);
    assert_eq!(attached(&view, cx).len(), 1);
}

#[gpui::test]
fn a_caret_follows_the_drag_and_goes_with_it(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach_with(&view, &program, idle(), cx);
    write(&view, DRAFT, cx);
    let landing = |cx: &VisualTestContext| {
        composer(&view, cx).read_with(cx, |input, _| input.landing_offset())
    };
    cx.simulate_event(FileDropEvent::Entered {
        position: over(&view, 4, cx),
        paths: ExternalPaths(vec![PathBuf::from("/work/a.png")].into()),
    });
    assert_eq!(landing(cx), Some(4));
    cx.simulate_event(FileDropEvent::Pending {
        position: over(&view, 12, cx),
    });
    assert_eq!(landing(cx), Some(12));
    let above = cx.debug_bounds("chat-view").unwrap().origin + point(px(40.), px(40.));
    cx.simulate_event(FileDropEvent::Pending { position: above });
    assert_eq!(landing(cx), None);
    cx.simulate_event(FileDropEvent::Pending {
        position: over(&view, 4, cx),
    });
    cx.simulate_event(FileDropEvent::Exited);
    cx.run_until_parked();
    assert_eq!(landing(cx), None);
}

#[gpui::test]
fn taking_a_file_off_takes_its_name_and_undo_brings_both_back(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach_with(&view, &program, idle(), cx);
    write(&view, DRAFT, cx);
    drop_at(over(&view, 12, cx), &["/one/a.png", "/two/a.png"], cx);
    let both = "Use sunrise [a.png] [a.png 2] by day.";
    assert_eq!(draft(&view, cx), both);
    // The same file again is one attachment, named twice.
    drop_at(over(&view, 0, cx), &["/two/a.png"], cx);
    assert_eq!(draft(&view, cx), format!("[a.png 2] {both}"));
    assert_eq!(attached(&view, cx).len(), 2);
    let pane = view.read_with(cx, |view, _| {
        view.chats.panes().next().unwrap().target.pane_id.clone()
    });
    view.update(cx, |view, cx| view.detach_chat_file(&pane, 0, cx));
    assert_eq!(draft(&view, cx), "[a.png] Use sunrise [a.png] by day.");
    let undo = |cx: &mut VisualTestContext| {
        view.update(cx, |view, cx| {
            let pane = view.chats.pane_mut(&pane).unwrap();
            let input = pane.composer.clone().unwrap();
            input.update(cx, |input, cx| {
                input.restore(false, &mut pane.attachments, cx)
            });
        });
    };
    undo(cx);
    assert_eq!(draft(&view, cx), format!("[a.png 2] {both}"));
    assert_eq!(attached(&view, cx).len(), 2);
    undo(cx);
    undo(cx);
    assert_eq!(draft(&view, cx), DRAFT);
    assert!(attached(&view, cx).is_empty());
}

#[gpui::test]
fn a_file_there_is_no_room_for_is_not_named(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach_with(&view, &program, idle(), cx);
    let paths: Vec<String> = (0..=MAX_ATTACHMENTS)
        .map(|index| format!("/work/{index}.png"))
        .collect();
    let paths: Vec<&str> = paths.iter().map(String::as_str).collect();
    drop_at(over(&view, 0, cx), &paths, cx);
    let text = draft(&view, cx);
    assert_eq!(attached(&view, cx).len(), MAX_ATTACHMENTS);
    assert!(
        text.ends_with(&format!("[{}.png]", MAX_ATTACHMENTS - 1)),
        "{text}"
    );
}

#[gpui::test]
fn names_follow_their_files_as_copies_to_a_host_finish_or_stop(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach_with(&view, &program, idle(), cx);
    let pane = view.read_with(cx, |view, _| {
        view.chats.panes().next().unwrap().target.pane_id.clone()
    });
    // Two files of one name are on their way, and named in the draft.
    view.update(cx, |view, cx| {
        let pane = view.chats.pane_mut(&pane).unwrap();
        for _ in 0..2 {
            pane.uploads.push(Upload::sample(&["a.png"], vec![1], 0));
        }
        let names = pane.file_markers();
        let input = pane.composer.clone().unwrap();
        input.update(cx, |input, cx| {
            input.place_markers(0, &names, None, cx);
        });
        pane.sync_markers(cx);
    });
    assert_eq!(draft(&view, cx), "[a.png] [a.png 2]");
    // The second arrives first, so the prompt lists it first.
    view.update(cx, |view, cx| {
        let pane = view.chats.pane_mut(&pane).unwrap();
        let before = pane.file_markers();
        pane.uploads.pop();
        pane.receive_files(vec!["/host/a.png".into()], None, None, cx);
        pane.markers_moved(before, 1..2, Some(0), None, None, cx);
    });
    assert_eq!(draft(&view, cx), "[a.png 2] [a.png]");
    // The other is stopped, and its name goes.
    view.update(cx, |view, cx| {
        let pane = view.chats.pane_mut(&pane).unwrap();
        let before = pane.file_markers();
        pane.uploads.clear();
        pane.markers_moved(before, 1..2, None, None, None, cx);
    });
    assert_eq!(draft(&view, cx), "[a.png]");
}

#[gpui::test]
fn a_file_dropped_on_a_name_lands_beside_it(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach_with(&view, &program, idle(), cx);
    drop_at(over(&view, 0, cx), &["/work/first.png"], cx);
    drop_at(over(&view, 2, cx), &["/work/b.png"], cx);
    drop_at(
        over(&view, "[b.png] [first.p".len(), cx),
        &["/work/c.png"],
        cx,
    );
    assert_eq!(draft(&view, cx), "[b.png] [first.png] [c.png]");
}

#[gpui::test]
fn a_file_dropped_right_after_typing_still_lands(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach_with(&view, &program, idle(), cx);
    write(&view, DRAFT, cx);
    // GPUI holds hover back after a key until the mouse moves.
    cx.simulate_keystrokes("right");
    drop_at(over(&view, 12, cx), &["/work/a.png"], cx);
    assert_eq!(draft(&view, cx), "Use sunrise [a.png] by day.");
}

/// A drop at the draft's end whose file is still being copied.
fn drop_copying(
    view: &Entity<crate::SheprdWindow>,
    cx: &mut VisualTestContext,
) -> crate::multiline_input::DropId {
    view.update(cx, |view, cx| {
        let pane = view.chats.panes_mut().next().unwrap();
        pane.uploads.push(Upload::sample(&["a.png"], vec![1], 0));
        let name = pane.file_markers().pop().unwrap();
        let input = pane.composer.clone().unwrap();
        input
            .update(cx, |input, cx| {
                input.place_markers(input.text().len(), &[name], None, cx)
            })
            .unwrap()
    })
}

/// The copy at `index` of those under way arrives as `path`, or stops.
fn settle(
    view: &Entity<crate::SheprdWindow>,
    drop: crate::multiline_input::DropId,
    index: usize,
    path: Option<&str>,
    cx: &mut VisualTestContext,
) {
    view.update(cx, |view, cx| {
        let pane = view.chats.panes_mut().next().unwrap();
        let before = pane.file_markers();
        let held = pane.attachments.len();
        pane.uploads.remove(index);
        if let Some(path) = path {
            pane.receive_files(vec![path.into()], None, None, cx);
        }
        let moved = held + index..held + index + 1;
        pane.markers_moved(before, moved, path.map(|_| held), None, Some(drop), cx);
    });
}

fn undo(view: &Entity<crate::SheprdWindow>, cx: &mut VisualTestContext) {
    view.update(cx, |view, cx| {
        let pane = view.chats.panes_mut().next().unwrap();
        let input = pane.composer.clone().unwrap();
        input.update(cx, |input, cx| {
            input.restore(false, &mut pane.attachments, cx)
        });
    });
}

#[gpui::test]
fn one_undo_takes_back_a_copied_file_with_its_name(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach_with(&view, &program, idle(), cx);
    write(&view, "See", cx);
    let first = drop_copying(&view, cx);
    composer(&view, cx).update(cx, |input, cx| input.paste(" and", cx));
    let second = drop_copying(&view, cx);
    assert_eq!(draft(&view, cx), "See [a.png] and [a.png 2]");
    settle(&view, second, 1, Some("/two/a.png"), cx);
    settle(&view, first, 0, Some("/one/a.png"), cx);
    assert_eq!(draft(&view, cx), "See [a.png 2] and [a.png]");
    let one = [PathBuf::from("/one/a.png")];
    // Each step back leaves the names and the files of that moment.
    undo(&view, cx);
    assert_eq!(draft(&view, cx), "See [a.png] and");
    assert_eq!(attached(&view, cx), one);
    undo(&view, cx);
    assert_eq!(draft(&view, cx), "See [a.png]");
    assert_eq!(attached(&view, cx), one);
    undo(&view, cx);
    assert_eq!(draft(&view, cx), "See");
    assert!(attached(&view, cx).is_empty());
}

#[gpui::test]
fn undo_does_not_bring_back_the_name_of_a_copy_that_stopped(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach_with(&view, &program, idle(), cx);
    write(&view, "See", cx);
    let drop = drop_copying(&view, cx);
    composer(&view, cx).update(cx, |input, cx| input.paste(" now", cx));
    settle(&view, drop, 0, None, cx);
    undo(&view, cx);
    assert!(!draft(&view, cx).contains("a.png"), "{}", draft(&view, cx));
}

#[gpui::test]
fn names_change_once_the_input_method_is_done(cx: &mut TestAppContext) {
    use gpui::EntityInputHandler as _;
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach_with(&view, &program, idle(), cx);
    drop_copying(&view, cx);
    let second = drop_copying(&view, cx);
    let input = composer(&view, cx);
    let compose = |text: &str, done: bool, cx: &mut VisualTestContext| {
        cx.update(|window, cx| {
            input.update(cx, |input, cx| {
                if done {
                    input.replace_text_in_range(None, text, window, cx);
                } else {
                    input.replace_and_mark_text_in_range(None, text, None, window, cx);
                }
            });
        });
    };
    compose("n", false, cx);
    settle(&view, second, 1, Some("/two/a.png"), cx);
    assert_eq!(draft(&view, cx), "[a.png] [a.png 2]n");
    compose("に", true, cx);
    assert_eq!(draft(&view, cx), "[a.png 2] [a.png]に");
}
