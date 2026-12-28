//! Files dropped between the words of a draft: where a drag would land, the
//! markers the drop leaves there (`[shot.png]`), and keeping those in step
//! with the files that go out with the prompt.

use super::{
    DropId, FileKey, LineShape, MultilineInput, Names, caret_position,
    names::{arrived, marker},
    row_left,
};
use crate::text_editing::Editing;
use gpui::{
    App, Bounds, Context, DragMoveEvent, ExternalPaths, Pixels, Point, Window, fill, point, px,
    rgb, size,
};
use std::{ops::Range, path::PathBuf};

/// How far around the text a drop still counts as on it: a draft of one line
/// is a thin target.
const REACH: Pixels = px(6.);
/// The caret showing where a drop lands, wider than the typing one.
const LANDING_WIDTH: Pixels = px(2.);

impl MultilineInput {
    /// The place in the text a file dropped at `position` goes to, or
    /// `None` when it is not over the text, there are no words yet to place it
    /// between, or the field takes no files: only a chat's draft, which keeps
    /// a history, does.
    pub(crate) fn drop_offset(&self, position: Point<Pixels>) -> Option<usize> {
        if self.history.is_none() || self.is_composing() || self.edit.text.trim().is_empty() {
            return None;
        }
        self.bounds?
            .dilate(REACH)
            .contains(&position)
            .then(|| self.index_for_point(position))
            .flatten()
            .map(|offset| self.beside_marker(offset))
    }

    /// `offset`, or the nearer end of the marker it falls inside: a file never
    /// lands in another's name.
    fn beside_marker(&self, offset: usize) -> usize {
        self.markers()
            .flat_map(|marker| self.edit.text.match_indices(marker))
            .map(|(at, found)| at..at + found.len())
            .find(|range| range.start < offset && offset < range.end)
            .map_or(offset, |range| {
                if offset - range.start <= range.end - offset {
                    range.start
                } else {
                    range.end
                }
            })
    }

    /// Follows files dragged anywhere in the window: GPUI reports each move
    /// to every listener, wherever the pointer is.
    pub(super) fn files_dragged(
        &mut self,
        event: &DragMoveEvent<ExternalPaths>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let landing = self.drop_offset(event.event.position);
        if self.landing != landing {
            self.landing = landing;
            cx.notify();
        }
    }

    /// Follows the prompt's files as they change: their markers in the text
    /// become those of `names`, or go with their file. An input method owns
    /// the text it is composing, so then this waits for it.
    pub(crate) fn set_names(&mut self, names: Names, cx: &mut Context<Self>) {
        let Some(history) = &self.history else { return };
        if *self.waiting.as_ref().unwrap_or(&history.names) == names {
            return;
        }
        self.waiting = Some(names);
        if self.settle_names(false) {
            self.did_edit(true, cx);
        }
        cx.notify();
    }

    /// Writes the text with the names to come, unless it still is being
    /// composed; whether it changed. `composed` says they waited for that.
    pub(super) fn settle_names(&mut self, composed: bool) -> bool {
        if self.is_composing() {
            return false;
        }
        let Some(names) = self.waiting.take() else {
            return false;
        };
        self.history
            .as_mut()
            .is_some_and(|history| history.rename(&mut self.edit, names, composed))
    }

    /// Takes a file off the prompt, which held `files` and now names those
    /// of `names`: one step to undo.
    pub(crate) fn detach_file(
        &mut self,
        names: Names,
        files: Vec<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        if self.is_composing() {
            self.files_changed(files, None, cx);
        } else {
            self.checkpoint(Some(files));
        }
        self.set_names(names, cx);
    }

    /// Puts the markers of `dropped` in the text at `offset`, spaced from the
    /// words around; `names` has them. `files` is what the prompt held before
    /// the drop, for one undo to take back both; `None` when the files join it
    /// later, which gives the drop's name for [`Self::join_drop`].
    pub(crate) fn place_markers(
        &mut self,
        offset: usize,
        dropped: &[FileKey],
        names: Names,
        files: Option<Vec<PathBuf>>,
        cx: &mut Context<Self>,
    ) -> Option<DropId> {
        self.landing = None;
        let markers: Vec<_> = dropped
            .iter()
            .filter_map(|file| marker(&names, file))
            .map(str::to_owned)
            .collect();
        let drop = match (&mut self.history, files) {
            (Some(history), None) => Some(history.record_drop(self.edit.clone())),
            (_, files) => {
                self.checkpoint(files);
                None
            }
        };
        let mut at = offset.min(self.edit.text.len());
        while !self.edit.text.is_char_boundary(at) {
            at -= 1;
        }
        // The caret keeps the place if the drop renames a file before it.
        self.edit = Editing {
            anchor: at,
            cursor: at,
            text: std::mem::take(&mut self.edit.text),
            ..Editing::default()
        };
        self.waiting = Some(names);
        let renamed = self.settle_names(false);
        let at = self.edit.cursor;
        let inserted = spaced(&self.edit.text, at, &markers);
        self.edit.text.insert_str(at, &inserted);
        self.edit.cursor = at + inserted.len();
        self.edit.anchor = self.edit.cursor;
        self.did_edit(renamed || !inserted.is_empty(), cx);
        drop
    }

    /// The files of the batch `batch` are on the host, at `paths`: from here
    /// they go by those, in the text and all of its history.
    pub(crate) fn copies_arrived(&mut self, batch: u64, paths: &[PathBuf]) {
        if let Some(history) = &mut self.history {
            history.copies_arrived(batch, paths);
            if let Some(names) = &mut self.waiting {
                arrived(names, batch, paths);
            }
        }
    }

    /// Makes one undo of `drop` take back its text and the files `added` to
    /// the prompt just now.
    pub(crate) fn join_drop(&mut self, drop: DropId, added: &[PathBuf]) {
        if let Some(history) = &mut self.history {
            history.join_drop(drop, added);
        }
    }

    fn markers(&self) -> impl Iterator<Item = &str> {
        self.history
            .iter()
            .flat_map(|history| history.names.iter())
            .map(|(_, marker)| marker.as_str())
    }

    /// Tints the markers, under the text.
    pub(super) fn paint_markers(
        &self,
        shape: &[LineShape],
        bounds: Bounds<Pixels>,
        window: &mut Window,
    ) {
        let tint = rgb(self.theme.primary_wash());
        for marker in self.markers() {
            for (at, found) in self.edit.text.match_indices(marker) {
                self.paint_range(at..at + found.len(), tint, shape, bounds, window);
            }
        }
    }

    /// Fills behind `range` of the text, on each visual row it covers.
    pub(super) fn paint_range(
        &self,
        range: Range<usize>,
        color: gpui::Rgba,
        shape: &[LineShape],
        bounds: Bounds<Pixels>,
        window: &mut Window,
    ) {
        let line_height = self.font.line_height();
        let mut y = bounds.top() - self.scroll;
        for line in shape {
            if range.end > line.range.start && range.start < line.range.end {
                let start = range.start.max(line.range.start) - line.range.start;
                let end = range.end.min(line.range.end) - line.range.start;
                let spans = line.carets.spans(start..end);
                for (k, row) in line.rows.iter().enumerate() {
                    let top = y + px(line_height * k as f32);
                    let origin = row_left(bounds, row);
                    for span in &spans {
                        let s = f32::from(span.start).max(row.start_x).min(row.end_x);
                        let e = f32::from(span.end).min(row.end_x).max(row.start_x);
                        if s < e {
                            window.paint_quad(fill(
                                Bounds::from_corners(
                                    point(origin + px(s - row.start_x), top),
                                    point(origin + px(e - row.start_x), top + px(line_height)),
                                ),
                                color,
                            ));
                        }
                    }
                }
            }
            y += px(line_height * line.rows.len() as f32);
        }
    }

    /// The caret showing where the dragged files would go. A drag that left
    /// the window or ended says nothing here, so its place goes now.
    pub(super) fn paint_landing(
        &mut self,
        shape: &[LineShape],
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &App,
    ) {
        if !cx.has_active_drag() {
            self.landing = None;
        }
        let Some(offset) = self.landing else { return };
        let line_height = px(self.font.line_height());
        let (x, top) = match caret_position(shape, line_height, offset) {
            Some(spot) => {
                let row = &shape[spot.line].rows[spot.row];
                (
                    row_left(bounds, row) + px(spot.x - row.start_x),
                    bounds.top() + spot.y - self.scroll,
                )
            }
            None if super::is_rtl() => (bounds.right() - LANDING_WIDTH, bounds.top()),
            None => (bounds.left(), bounds.top()),
        };
        window.paint_quad(fill(
            Bounds::new(point(x, top), size(LANDING_WIDTH, line_height)),
            rgb(self.theme.primary()),
        ));
    }
}

#[cfg(test)]
impl MultilineInput {
    /// The middle of the row at `offset`, where a pointer would aim for it.
    #[allow(clippy::unwrap_used)]
    pub(crate) fn point_of(&self, offset: usize) -> Point<Pixels> {
        let bounds = self.bounds.unwrap();
        let line_height = px(self.font.line_height());
        let (x, y) = caret_position(self.lines.as_ref().unwrap(), line_height, offset)
            .map_or((px(0.), px(0.)), |spot| (px(spot.x), spot.y));
        bounds.origin + point(x + px(1.), y + line_height / 2.)
    }

    pub(crate) fn landing_offset(&self) -> Option<usize> {
        self.landing
    }
}

/// `markers` as they read at `at` in `text`: a space apart, one from a word
/// they would touch, and one to type after at the end of a line.
fn spaced(text: &str, at: usize, markers: &[String]) -> String {
    let mut out = markers.join(" ");
    if out.is_empty() {
        return out;
    }
    if text[..at]
        .chars()
        .next_back()
        .is_some_and(|ch| !ch.is_whitespace())
    {
        out.insert(0, ' ');
    }
    if text[at..]
        .chars()
        .next()
        .is_none_or(|ch| ch == '\n' || !ch.is_whitespace())
    {
        out.push(' ');
    }
    out
}

#[cfg(test)]
mod tests;
