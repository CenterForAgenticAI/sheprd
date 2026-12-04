//! Cached cell-painting child of [`CoreTerminalView`]. Holding only a weak
//! handle to its owner lets GPUI replay the painted scene on unrelated window
//! redraws (sidebar hovers, typing in another split pane) while keeping
//! `CoreTerminalView`'s `Arc<FrameData>` uniquely owned for in-place row
//! patching.

use super::{CoreTerminalView, Look, slide::Sliding};
use crate::terminal_painter::{Highlight, ImageTarget, PlacedImages, TerminalPainter};
use gpui::{prelude::*, *};
use sheprd_backend::FrameData;
use std::{cell::RefCell, ops::Range, rc::Rc, sync::Arc};

/// Snapshot of the cheap keys that decide whether the painted cell scene is
/// still valid.
#[derive(PartialEq)]
pub(super) struct PaintKey {
    pub(super) frame_generation: u64,
    pub(super) graphics_ptr: usize,
    pub(super) images_ptr: usize,
    pub(super) look: Look,
    pub(super) highlights: Vec<Highlight>,
    pub(super) link_rows: Vec<(u16, Range<u16>)>,
    pub(super) veiled: bool,
    pub(super) sliding: bool,
}

pub(super) struct CellsView {
    owner: WeakEntity<CoreTerminalView>,
    painter: Rc<RefCell<TerminalPainter>>,
    key: Option<PaintKey>,
    sliding: Option<Sliding>,
}

impl CellsView {
    pub(super) fn new(
        owner: WeakEntity<CoreTerminalView>,
        painter: Rc<RefCell<TerminalPainter>>,
    ) -> Self {
        Self {
            owner,
            painter,
            key: None,
            sliding: None,
        }
    }

    pub(super) fn with_key(
        owner: WeakEntity<CoreTerminalView>,
        painter: Rc<RefCell<TerminalPainter>>,
        key: PaintKey,
        sliding: Option<Sliding>,
    ) -> Self {
        Self {
            owner,
            painter,
            key: Some(key),
            sliding,
        }
    }

    pub(super) fn painter(&self) -> Rc<RefCell<TerminalPainter>> {
        self.painter.clone()
    }

    /// True when the cached scene no longer matches `key` and must be replaced
    /// with a fresh view so GPUI paints the new cells on this very frame.
    pub(super) fn needs_repaint(&self, key: &PaintKey) -> bool {
        key.sliding || self.key.as_ref() != Some(key)
    }
}

impl Render for CellsView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(owner) = self.owner.upgrade() else {
            return canvas(|_, _, _| {}, |_, _, _, _| {}).size_full();
        };
        let (frame, graphics, images, look, highlights, link_rows): (
            Option<Arc<FrameData>>,
            _,
            _,
            _,
            _,
            _,
        ) = owner.update(cx, |view, _| {
            let mut highlights = view.find_highlights();
            highlights.extend(view.copy_mode_highlights());
            highlights.extend(view.highlights());
            (
                view.frame_to_paint(),
                view.screen.graphics.clone(),
                view.screen.images.0.clone(),
                view.look.clone(),
                highlights,
                view.link_rows(),
            )
        });
        let painter = self.painter.clone();
        let sliding = self.sliding.take();
        canvas(
            |_, _, _| {},
            move |bounds, _, window, cx| {
                let Some(frame) = &frame else {
                    return;
                };
                window.with_content_mask(Some(ContentMask { bounds }), |window| {
                    let row = |rows: f32| point(px(0.), px(rows * look.cell_height));
                    let mut origin = bounds.origin;
                    if let Some(sliding) = &sliding {
                        origin -= row(sliding.lift);
                        painter.borrow_mut().paint_frame(
                            &sliding.behind,
                            origin + row(sliding.behind_at),
                            Some(bounds.size),
                            look.ground,
                            look.cell_width,
                            &look.font,
                            &[],
                            &[],
                            None,
                            None,
                            window,
                            cx,
                        );
                    }
                    painter.borrow_mut().paint_frame(
                        frame,
                        origin,
                        Some(bounds.size),
                        look.ground,
                        look.cell_width,
                        &look.font,
                        &highlights,
                        &[],
                        None,
                        (!graphics.is_empty()).then_some(PlacedImages {
                            placements: &graphics,
                            images: &images,
                            target: ImageTarget::Main,
                        }),
                        window,
                        cx,
                    );
                    if !link_rows.is_empty() {
                        painter.borrow().paint_link(
                            frame,
                            bounds.origin,
                            look.cell_width,
                            &link_rows,
                            window,
                        );
                    }
                });
            },
        )
        .size_full()
    }
}
