//! A resize rewraps a herdr-core view's text, so the history points a
//! selection or a read named before it hold other text after.

use super::{
    history::{frame, shown},
    worker::until,
};
use gpui::{Modifiers, MouseButton, point as at, px};
use sheprd_backend::{HistoryAnswer, ScrollMetrics, SurfaceUpdate};

/// The view's screen, rewrapped twelve columns wide at text revision 5.
fn rewrapped() -> Vec<SurfaceUpdate> {
    vec![
        SurfaceUpdate::Frame(frame(12, 3)),
        SurfaceUpdate::Scroll {
            metrics: ScrollMetrics {
                offset: 0,
                history: 6,
                rows: 3,
                full: false,
            },
            revision: 5,
        },
    ]
}

#[gpui::test]
fn a_resize_drops_the_selection_and_a_copy_asked_for_before_it(cx: &mut gpui::TestAppContext) {
    let (view, cx, backend) = shown(cx);
    cx.run_until_parked();
    let bounds = cx.update(|_, cx| view.read(cx).bounds()).unwrap();
    let cell =
        |column: f32, row: f32| bounds.origin + at(px(8.5 * column + 1.), px(17. * row + 1.));
    cx.simulate_mouse_down(cell(1., 1.), MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(cell(3., 2.), Some(MouseButton::Left), Modifiers::none());
    cx.simulate_mouse_up(cell(3., 2.), MouseButton::Left, Modifiers::none());
    backend
        .answers
        .lock()
        .unwrap()
        .push(HistoryAnswer::Text("rewrapped".into()));
    cx.update(|window, cx| view.update(cx, |view, cx| view.poll(window, cx)));
    // The resize reaches the worker, but not yet the view, before the copy.
    backend.push(rewrapped());
    until(|| cx.update(|_, cx| view.read(cx).changed().then_some(())));
    cx.update(|_, cx| view.update(cx, |view, _| assert!(view.copy_selection())));
    until(|| {
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.poll(window, cx);
                (!view.copy_pending()).then_some(())
            })
        })
    });
    cx.update(|_, cx| assert!(cx.read_from_clipboard().is_none()));
    // The rows selected before it no longer hold the selected text.
    cx.update(|_, cx| view.update(cx, |view, _| assert!(!view.copy_selection())));
}

#[gpui::test]
fn relinking_at_the_measured_grid_sends_pixels_without_an_extra_resize(
    cx: &mut gpui::TestAppContext,
) {
    use super::worker::Scripted;
    use crate::core_terminals::worker::{self, Command};
    let (view, cx, _) = shown(cx);
    cx.run_until_parked();
    let (id, size) = cx.update(|_, cx| {
        let view = view.read(cx);
        (view.terminal().clone(), view.size().unwrap())
    });
    let backend = Scripted::default();
    let grid = super::accessibility::look().grid(size);
    let link =
        worker::spawn_on_grid(backend.clone(), id, grid, sheprd_backend::Role::Active).unwrap();
    cx.update(|_, cx| view.update(cx, |view, cx| view.relink(link, cx)));
    cx.run_until_parked();
    until(|| {
        backend
            .received
            .lock()
            .unwrap()
            .iter()
            .any(|cmd| matches!(cmd, Command::CellPixels(..)))
            .then_some(())
    });
    // A command after layout establishes a FIFO barrier. Seeing only
    // CellPixels can race a redundant Resize immediately behind it.
    use gpui::EntityInputHandler as _;
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.replace_text_in_range(None, "barrier", window, cx)
        })
    });
    until(|| {
        backend
            .received
            .lock()
            .unwrap()
            .iter()
            .any(|cmd| matches!(cmd, Command::Input(_)))
            .then_some(())
    });
    let commands = backend.received.lock().unwrap();
    assert_eq!(
        commands
            .iter()
            .filter(|cmd| matches!(cmd, Command::CellPixels(..)))
            .collect::<Vec<_>>(),
        [&Command::CellPixels(9, 17)],
        "layout must not resend the initial cell size"
    );
    assert_eq!(
        commands
            .iter()
            .filter(|cmd| matches!(cmd, Command::Resize(_)))
            .count(),
        1,
        "only the initial attach"
    );
}
