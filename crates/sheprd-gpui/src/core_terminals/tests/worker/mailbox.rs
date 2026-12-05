//! The mailbox hands the view each answer with a screen at least as new as
//! the one the worker showed before making it.

use super::super::super::{screen::Screen, worker::Mailbox};
use sheprd_backend::{HistoryAnswer, ScrollMetrics};
use std::sync::Arc;

#[test]
fn an_answer_never_comes_with_an_older_screen_than_it_was_made_from() {
    let mailbox = Arc::new(Mailbox::default());
    let rounds = 20_000u64;
    let worker = {
        let mailbox = Arc::clone(&mailbox);
        std::thread::spawn(move || {
            // As the worker does: each screen first, then what it answers.
            for revision in 1..=rounds {
                mailbox
                    .update(|pending| pending.scroll = Some((ScrollMetrics::default(), revision)));
                mailbox.answer(revision, Ok(HistoryAnswer::Done));
            }
        })
    };
    let mut screen = Screen::default();
    let mut seen = 0;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while seen < rounds {
        assert!(
            std::time::Instant::now() < deadline,
            "only answers up to {seen} arrived"
        );
        let (pending, answers) = mailbox.take_with_answers();
        let Some(pending) = pending else {
            std::hint::spin_loop();
            continue;
        };
        screen.apply_pending(pending);
        for (made_at, _) in answers {
            assert!(
                made_at <= screen.revision,
                "answer from revision {made_at} came with screen {}",
                screen.revision
            );
            seen = made_at;
        }
    }
    worker.join().unwrap();
}

#[test]
fn bells_and_clipboard_writes_are_taken_with_the_answers_once() {
    let mailbox = Mailbox::default();
    mailbox.update(|pending| {
        pending.bells = 2;
        pending.clipboard = Some("copied".into());
    });
    mailbox.answer(1, Ok(HistoryAnswer::Done));
    let mut screen = Screen::default();
    let (pending, answers) = mailbox.take_with_answers();
    let (bells, clipboard) = screen.apply_pending(pending.unwrap());
    assert_eq!((bells, clipboard.as_deref()), (2, Some("copied")));
    assert_eq!(answers.len(), 1);
    // A later screen does not ring or copy them again.
    mailbox.update(|pending| pending.scroll = Some((ScrollMetrics::default(), 1)));
    let (bells, clipboard) = screen.apply_pending(mailbox.take_with_answers().0.unwrap());
    assert_eq!((bells, clipboard), (0, None));
}

#[test]
fn row_patches_mutate_uniquely_owned_frame_in_place() {
    use sheprd_backend::{FrameData, PaneSurfacePatchRow, SurfaceUpdate};
    use sheprd_client::protocol::{CellData, CursorState};

    let cell = |symbol: &str| CellData {
        symbol: symbol.into(),
        fg: 0,
        bg: 0,
        modifier: 0,
        skip: false,
        hyperlink: None,
    };
    let frame = FrameData {
        cells: vec![cell("a"), cell("b"), cell("c"), cell("d")],
        width: 2,
        height: 2,
        cursor: Some(CursorState {
            x: 0,
            y: 0,
            visible: true,
            shape: 0,
        }),
        hyperlinks: Vec::new(),
        graphics: Vec::new(),
    };
    let mailbox = Mailbox::default();
    mailbox.update(|pending| pending.apply(SurfaceUpdate::Frame(frame)));
    let mut screen = Screen::default();
    screen.apply_pending(mailbox.take_with_answers().0.unwrap());
    let before_ptr = Arc::as_ptr(screen.frame.as_ref().unwrap());

    mailbox.update(|pending| {
        pending.apply(SurfaceUpdate::Rows {
            cursor: Some(CursorState {
                x: 1,
                y: 0,
                visible: true,
                shape: 0,
            }),
            rows: vec![PaneSurfacePatchRow {
                y: 0,
                x: 0,
                cells: vec![cell("x"), cell("b")],
            }],
        });
    });
    screen.apply_pending(mailbox.take_with_answers().0.unwrap());
    let after = screen.frame.as_ref().unwrap();
    assert_eq!(
        Arc::as_ptr(after),
        before_ptr,
        "row patch should mutate the uniquely owned FrameData in place without cloning the grid"
    );
    assert_eq!(after.cells[0].symbol, "x");
    assert_eq!(after.cells[2].symbol, "c");
    assert_eq!(after.cursor.as_ref().map(|cursor| cursor.x), Some(1));
}

#[test]
fn mailbox_updates_and_answers_wake_the_registered_notifier() {
    use std::pin::pin;
    use std::task::{Context, Poll, Waker};

    let mailbox = Mailbox::default();
    let (tx, rx) = crate::wake::pair();
    mailbox.set_notifier(tx);

    let mut cx = Context::from_waker(Waker::noop());
    let mut fut = pin!(rx.recv());
    assert_eq!(fut.as_mut().poll(&mut cx), Poll::Pending);

    mailbox.update(|pending| pending.bells += 1);
    assert_eq!(fut.as_mut().poll(&mut cx), Poll::Ready(true));

    let mut fut = pin!(rx.recv());
    assert_eq!(fut.as_mut().poll(&mut cx), Poll::Pending);
    mailbox.answer(1, Ok(HistoryAnswer::Done));
    assert_eq!(fut.as_mut().poll(&mut cx), Poll::Ready(true));
}
