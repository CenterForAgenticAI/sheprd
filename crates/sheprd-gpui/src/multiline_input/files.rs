//! Files dropped between the words of a draft: where a drag would land, the
//! markers the drop leaves there (`[shot.png]`), and keeping those in step
//! with the files that go out with the prompt.

use super::{DropId, LineShape, MultilineInput, caret_position, row_left};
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

/// A marker and what it reads now, or `None` once its file is gone.
pub(crate) type Renamed = (String, Option<String>);

impl MultilineInput {
    /// The place in the text a file dropped at `position` goes to, or
    /// `None` when it is not over the text, or the field takes no files: only
    /// a chat's draft, which keeps a history, does.
    pub(crate) fn drop_offset(&self, position: Point<Pixels>) -> Option<usize> {
        if self.history.is_none() || self.is_composing() {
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
        self.markers
            .iter()
            .flat_map(|marker| self.edit.text.match_indices(marker.as_str()))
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

    /// The markers of the prompt's files, tinted where the text has them.
    pub(crate) fn set_markers(&mut self, markers: Vec<String>, cx: &mut Context<Self>) {
        if self.markers != markers {
            self.markers = markers;
            cx.notify();
        }
    }

    pub(crate) fn markers(&self) -> &[String] {
        &self.markers
    }

    /// Puts `markers` in the text at `offset`, spaced from the words around.
    /// `files` is what the prompt held before the drop, for one undo to take
    /// back both; `None` when the files join it later, which gives the drop's
    /// name for [`Self::settle_drop`].
    pub(crate) fn place_markers(
        &mut self,
        offset: usize,
        markers: &[String],
        files: Option<Vec<PathBuf>>,
        cx: &mut Context<Self>,
    ) -> Option<DropId> {
        self.landing = None;
        let drop = match (&mut self.history, files) {
            (Some(history), None) => Some(history.record_drop(self.edit.clone())),
            (_, files) => {
                self.checkpoint(files);
                None
            }
        };
        let text = &self.edit.text;
        let mut at = offset.min(text.len());
        while !text.is_char_boundary(at) {
            at -= 1;
        }
        let inserted = spaced(text, at, markers);
        let cursor = at + inserted.len();
        self.edit.text.insert_str(at, &inserted);
        self.edit = Editing {
            anchor: cursor,
            cursor,
            text: std::mem::take(&mut self.edit.text),
            ..Editing::default()
        };
        self.did_edit(!inserted.is_empty(), cx);
        drop
    }

    /// Makes the history read as if the files of `drop` had joined when they
    /// were dropped, or never been there when `added` is empty.
    pub(crate) fn settle_drop(&mut self, drop: DropId, renamed: &[Renamed], added: &[PathBuf]) {
        if let Some(history) = &mut self.history {
            history.settle_drop(drop, renamed, added);
        }
    }

    /// Makes the marker changes that waited for the input method, once it is
    /// done; whether the text changed.
    pub(super) fn settle_markers(&mut self) -> bool {
        if self.is_composing() {
            return false;
        }
        let mut changed = false;
        for renamed in std::mem::take(&mut self.unsettled) {
            if let Some(edit) = rewrite(&self.edit, &renamed) {
                self.edit = edit;
                changed = true;
            }
        }
        changed
    }

    /// Follows the prompt's files as they change: each marker becomes its new
    /// name, or goes with its file. `files` is the list before, when this is
    /// a step to undo.
    pub(crate) fn rename_markers(
        &mut self,
        renamed: &[Renamed],
        files: Option<Vec<PathBuf>>,
        cx: &mut Context<Self>,
    ) {
        // The input method owns the text it is composing.
        if self.is_composing() {
            self.unsettled.push(renamed.to_vec());
        }
        let rewritten = (!self.is_composing())
            .then(|| rewrite(&self.edit, renamed))
            .flatten();
        let Some(edit) = rewritten else {
            if let Some(files) = files {
                self.files_changed(files, None, cx);
            }
            return;
        };
        if files.is_some() {
            self.checkpoint(files);
        }
        self.edit = edit;
        self.did_edit(true, cx);
    }

    /// Tints the markers, under the text.
    pub(super) fn paint_markers(
        &self,
        shape: &[LineShape],
        bounds: Bounds<Pixels>,
        window: &mut Window,
    ) {
        let tint = rgb(self.theme.primary_wash());
        for marker in &self.markers {
            for (at, found) in self.edit.text.match_indices(marker.as_str()) {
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

/// `markers` as they read at `at` in `text`: a space apart, and one from a
/// word they would touch.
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
        .is_some_and(|ch| !ch.is_whitespace())
    {
        out.push(' ');
    }
    out
}

/// `edit` with every marker renamed at once, so two can trade names, and the
/// selection kept on the same words. `None` when nothing changes.
pub(super) fn rewrite(edit: &Editing, renamed: &[Renamed]) -> Option<Editing> {
    let text = edit.text.as_str();
    let mut out = String::with_capacity(text.len());
    let (mut anchor, mut cursor) = (edit.anchor, edit.cursor);
    let mut copied = 0;
    let mut from = 0;
    let mut changed = false;
    while let Some(start) = text[from..].find('[').map(|found| from + found) {
        let Some((old, new)) = renamed
            .iter()
            .find(|(old, _)| text[start..].starts_with(old.as_str()))
        else {
            from = start + 1;
            continue;
        };
        let mut end = start + old.len();
        from = end;
        if new.as_deref() == Some(old.as_str()) {
            continue;
        }
        changed = true;
        out.push_str(&text[copied..start]);
        // A marker that goes takes one of the two spaces it leaves meeting.
        if new.is_none()
            && text[end..].starts_with(' ')
            && out.chars().next_back().is_none_or(char::is_whitespace)
        {
            end += 1;
        }
        let new = new.as_deref().unwrap_or_default();
        for (was, now) in [(edit.anchor, &mut anchor), (edit.cursor, &mut cursor)] {
            if was > start {
                // Inside the marker counts as after it.
                *now = out.len() + new.len() + was.saturating_sub(end);
            }
        }
        out.push_str(new);
        copied = end;
        from = end;
    }
    changed.then(|| {
        out.push_str(&text[copied..]);
        Editing {
            text: out,
            anchor,
            cursor,
            marked: None,
        }
    })
}

#[cfg(test)]
mod tests;
