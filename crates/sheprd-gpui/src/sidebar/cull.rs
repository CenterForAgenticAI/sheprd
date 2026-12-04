//! Workspace rows of a long spaces list drawn as empty placeholders while
//! they are far out of view. GPUI lays out and paints every child of a
//! scrolled list, seen or not, and a workspace row is a deep tree: with tens
//! of hosts a sidebar frame took most of a display frame. A row more than a
//! viewport away is drawn as a box of the height it was laid out at, so the
//! rows in view and the scroll bar keep their places.
//!
//! A placeholder takes the height measured for the same workspace of the
//! same host with the same shape (its gap and the lines under it), never one
//! from another row that held its index before. Positions come from the last
//! frame, so they hold only while the rows before are the ones it laid out:
//! from the first row added, removed, moved or reshaped (a host folding, a
//! workspace closing), the rest of the list is drawn whole for that frame.
//! A change of the sidebar's look (its font, layout, style or width) forgets
//! every measurement. Short lists, and any row the window may need to reach
//! (the focused, picked or menu row, every row during a drag), are always
//! drawn whole.

use gpui::{Bounds, Div, Pixels, ScrollHandle, Styled, div, prelude::FluentBuilder, px};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
};

/// A fingerprint of what sets every row's height: the sidebar's font,
/// layout, style and width.
pub(super) fn fingerprint(look: &impl std::fmt::Debug) -> u64 {
    let mut hasher = DefaultHasher::new();
    format!("{look:?}").hash(&mut hasher);
    hasher.finish()
}

/// Lists of fewer workspace rows are always drawn whole: about fifteen hosts
/// of eight workspaces, whose frame takes a few milliseconds.
const LEAST_ROWS: usize = 120;

/// A workspace row: its host and workspace.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct RowKey {
    endpoint: String,
    workspace: String,
}

impl RowKey {
    pub(super) fn new(endpoint: &str, workspace: &str) -> Self {
        Self {
            endpoint: endpoint.to_owned(),
            workspace: workspace.to_owned(),
        }
    }
}

/// What decides a row's height besides its key: the gap above it, which
/// lines it carries under it, and its custom layout's line count.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Shape {
    gap: u32,
    lines: [bool; 6],
    custom: usize,
}

impl Shape {
    /// `lines` is whether it shows an origin, a note, ports, an upload in
    /// progress, and whether it is closed or being removed.
    pub(super) fn of(gap: f32, lines: [bool; 6], custom: usize) -> Self {
        Self {
            gap: gap.to_bits(),
            lines,
            custom,
        }
    }
}

/// The rows the last spaces list laid out, by index, for the next one.
#[derive(Default)]
pub(crate) struct Cull {
    last: RefCell<Vec<(usize, RowKey, Shape)>>,
    next: RefCell<Vec<(usize, RowKey, Shape)>>,
    /// The [`fingerprint`] of the look the last frame was laid out in.
    look: Cell<u64>,
    /// How many rows the last frame drew as placeholders.
    #[cfg(test)]
    placed: Cell<usize>,
    /// Draws every row whole, to compare against.
    #[cfg(test)]
    off: Cell<bool>,
}

/// One render's view of what the last frame laid out.
pub(super) struct Frame<'a> {
    cull: &'a Cull,
    known: HashMap<RowKey, (Shape, Bounds<Pixels>)>,
    /// The viewport, a viewport's height wider on each side, in the list's
    /// unscrolled coordinates.
    near: (Pixels, Pixels),
    /// Workspace rows asked about so far this frame.
    seen: Cell<usize>,
    /// Every row so far was the last frame's row at the same place, so the
    /// last frame's positions still hold.
    steady: Cell<bool>,
}

impl crate::SheprdWindow {
    /// Starts a render of the spaces list `width` wide.
    pub(super) fn spaces_culling(&self, width: f32) -> Frame<'_> {
        let config = &self.config;
        let shown = (
            &config.sidebar,
            config.layout,
            &config.sidebar_style,
            &config.sidebar_layout,
        );
        let look = fingerprint(&(shown, config.show_listening_ports, width.to_bits()));
        self.sidebar_cull.begin(&self.sidebar_scroll[0], look)
    }
}

impl Cull {
    /// Starts a render of the spaces list scrolled by `scroll`, in the look
    /// whose [`fingerprint`] is `look`.
    pub(super) fn begin<'a>(&'a self, scroll: &ScrollHandle, look: u64) -> Frame<'a> {
        self.next.borrow_mut().clear();
        let restyled = self.look.replace(look) != look;
        #[cfg(test)]
        self.placed.set(0);
        let last = self.last.borrow();
        let view = scroll.bounds();
        let height = view.size.height;
        #[cfg(test)]
        let height = if self.off.get() { px(0.) } else { height };
        let known = if restyled || last.len() < LEAST_ROWS || height <= px(0.) {
            HashMap::new()
        } else {
            last.iter()
                .filter_map(|(index, key, shape)| {
                    Some((key.clone(), (*shape, scroll.bounds_for_item(*index)?)))
                })
                .collect()
        };
        let offset = scroll.offset().y;
        Frame {
            cull: self,
            known,
            near: (
                view.top() - height - offset,
                view.bottom() + height - offset,
            ),
            seen: Cell::new(0),
            steady: Cell::new(true),
        }
    }
}

impl<'a> Frame<'a> {
    #[cfg(test)]
    fn with(
        cull: &'a Cull,
        known: HashMap<RowKey, (Shape, Bounds<Pixels>)>,
        near: (Pixels, Pixels),
    ) -> Self {
        cull.next.borrow_mut().clear();
        Self {
            cull,
            known,
            near,
            seen: Cell::new(0),
            steady: Cell::new(true),
        }
    }

    /// A placeholder for the row at `index`, when it is far out of view
    /// and was laid out last frame as it is now; None to draw it whole.
    /// `held` keeps it whole regardless.
    pub(super) fn placeholder(
        &self,
        index: usize,
        key: RowKey,
        shape: Shape,
        held: bool,
    ) -> Option<Div> {
        let place = self.seen.replace(self.seen.get() + 1);
        let same = self
            .cull
            .last
            .borrow()
            .get(place)
            .is_some_and(|(at, was, shaped)| *at == index && *was == key && *shaped == shape);
        self.steady.set(self.steady.get() && same);
        let height = self
            .steady
            .get()
            .then(|| self.far(&key, shape, held))
            .flatten();
        self.cull.next.borrow_mut().push((index, key, shape));
        let height = height?;
        #[cfg(test)]
        self.cull.placed.set(self.cull.placed.get() + 1);
        let gap = f32::from_bits(shape.gap);
        Some(
            div()
                .flex_none()
                .w_full()
                .h(height)
                .when(gap > 0., |row| row.mt(px(gap))),
        )
    }

    fn far(&self, key: &RowKey, shape: Shape, held: bool) -> Option<Pixels> {
        if held {
            return None;
        }
        let (known, bounds) = self.known.get(key)?;
        let (top, bottom) = self.near;
        (*known == shape && (bounds.bottom() < top || bounds.top() > bottom))
            .then_some(bounds.size.height)
    }
}

impl Drop for Frame<'_> {
    fn drop(&mut self) {
        let next = std::mem::take(&mut *self.cull.next.borrow_mut());
        *self.cull.last.borrow_mut() = next;
    }
}

#[cfg(test)]
mod tests;
