//! The platform text input boundary and the focus handle for the field.

use std::{
    ops::Range,
    path::{Path, PathBuf},
    sync::Arc,
    time::Instant,
};

use gpui::{
    App, Bounds, Context, EntityInputHandler, EventEmitter, FocusHandle, Focusable, Pixels, Point,
    UTF16Selection, Window, point, px,
};

use super::{CaretSpot, Changed, MultilineInput, caret_position, row_left, shape_lines};
use crate::text_editing::{Newlines, byte_range, to_utf16};

impl EventEmitter<Changed> for MultilineInput {}

impl Focusable for MultilineInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl MultilineInput {
    /// Opt in only for chat drafts. The same field can briefly collect a
    /// sign-in code, which must never be recalled into a prompt.
    pub(crate) fn reset_history(&mut self, enabled: bool) {
        self.killed.clear();
        self.history = enabled.then(Box::default);
    }

    pub(crate) fn can_restore(&self, redo: bool) -> bool {
        !self.is_composing() && self.history.as_ref().is_some_and(|h| h.available(redo))
    }

    /// Steps back, or forward, `files` with the text. The owner tells the
    /// names those files have with [`Self::set_names`].
    pub(crate) fn restore(&mut self, redo: bool, files: &mut Vec<PathBuf>, cx: &mut Context<Self>) {
        if !self.is_composing()
            && let Some(history) = &mut self.history
            && history.restore(redo, &mut self.edit, files)
        {
            self.selecting = false;
            self.did_edit(true, cx);
        }
    }

    pub(super) fn checkpoint(&mut self, files: Option<Vec<PathBuf>>) {
        if !self.is_composing()
            && let Some(history) = &mut self.history
        {
            history.record(self.edit.clone(), files);
        }
    }

    pub(crate) fn begin_paste(&mut self, text: &Arc<String>) {
        if let Some(history) = &mut self.history {
            history.begin_paste(&self.edit, text);
        }
    }

    pub(crate) fn files_changed(
        &mut self,
        files: Vec<PathBuf>,
        paste: Option<(Arc<String>, &Path)>,
        cx: &mut Context<Self>,
    ) {
        if let Some(history) = &mut self.history {
            history.files_changed(files, paste);
            cx.notify();
        }
    }

    pub(super) fn break_typing(&mut self) {
        if let Some(history) = &mut self.history {
            history.break_run();
        }
    }

    /// Delete the selection or extend to a boundary without recording
    /// the temporary selection as the user's original caret.
    pub(super) fn delete_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        if self.edit.selection().is_empty() && offset == self.edit.cursor {
            return;
        }
        self.checkpoint(None);
        if self.edit.selection().is_empty() {
            self.edit.select_to(offset, true);
        }
        let changed = self.edit.replace(None, "", false, None, Newlines::Keep);
        self.did_edit(changed, cx);
    }

    pub(crate) fn paste(&mut self, text: &str, cx: &mut Context<Self>) {
        self.replace(None, text, false, None, false, cx);
    }

    fn replace(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        marking: bool,
        selection: Option<Range<usize>>,
        typing: bool,
        cx: &mut Context<Self>,
    ) {
        let change = |edit: &mut crate::text_editing::Editing| {
            edit.replace(range, text, marking, selection, Newlines::Keep)
        };
        let changed = match &mut self.history {
            Some(history) => history.apply(&mut self.edit, typing, Instant::now(), change),
            None => change(&mut self.edit),
        };
        self.did_edit(changed, cx);
    }
}

impl EntityInputHandler for MultilineInput {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = byte_range(self.text(), range);
        *actual = Some(to_utf16(self.text(), range.start)..to_utf16(self.text(), range.end));
        Some(self.edit.text[range].into())
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let selection = self.edit.selection();
        Some(UTF16Selection {
            range: to_utf16(self.text(), selection.start)..to_utf16(self.text(), selection.end),
            reversed: self.edit.cursor < self.edit.anchor,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.edit
            .marked
            .as_ref()
            .map(|r| to_utf16(self.text(), r.start)..to_utf16(self.text(), r.end))
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.edit.marked = None;
        if self.settle_names(true) {
            self.did_edit(true, cx);
        }
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let typing = range.is_none()
            && !self.is_composing()
            && !text.is_empty()
            && !text.contains(['\r', '\n']);
        self.replace(range, text, false, None, typing, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selection: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.replace(range, text, true, selection, false, cx);
    }

    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        _: Bounds<Pixels>,
        window: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let bounds = self.bounds?;
        let line_height = px(self.font.line_height());
        let range = byte_range(self.text(), range);
        // An empty field's caret waits where text starts; the input
        // method's box is there. A previous long text may have left a
        // scroll behind until the next paint; the empty caret belongs at
        // the field's top, not above it by that stale scroll.
        if self.text().is_empty() {
            let x = match crate::direction::is_rtl() {
                false => bounds.left(),
                true => (bounds.right() - px(1.)).max(bounds.left()),
            };
            return Some(Bounds::from_corners(
                point(x, bounds.top()),
                point(x, (bounds.top() + line_height).min(bounds.bottom())),
            ));
        }
        // The platform can ask mid-composition, right after the marked
        // text arrived and before the next frame relaid the field. Shape
        // the current text then: the old lines would place the candidate
        // window by the previous text, or give no answer, which the
        // platform reads as the screen's origin. Keep the result, as
        // Wayland asks once per composed character.
        if self.lines_stale || self.lines.is_none() {
            self.lines = Some(shape_lines(
                &self.edit.text,
                self.theme.foreground,
                self.edit.marked.clone(),
                &self.font,
                bounds.size.width,
                window,
            )?);
            self.lines_stale = false;
        }
        let lines = self.lines.as_ref()?;
        // The scroll is the previous text's until the next paint: answer
        // from the one that paint will use, given the field's height.
        let scroll = self.scroll_for(lines, bounds.size.height);
        let start = caret_position(lines, line_height, range.start)?;
        let end = caret_position(lines, line_height, range.end)?;
        let abs_x = |spot: CaretSpot| {
            let line = &lines[spot.line];
            let row = &line.rows[spot.row];
            row_left(bounds, row) + px(spot.x - row.start_x)
        };
        // A row away from the caret may be scrolled out of the field: keep a
        // whole row on it, for the candidate window to open beside.
        let last_top = (bounds.bottom() - line_height).max(bounds.top());
        let top = |spot: CaretSpot| (bounds.top() + spot.y - scroll).clamp(bounds.top(), last_top);
        let bottom = |spot: CaretSpot| (top(spot) + line_height).min(bounds.bottom());
        if start.line == end.line && start.row == end.row {
            return Some(Bounds::from_corners(
                point(abs_x(start), top(start)),
                point(abs_x(end), bottom(start)),
            ));
        }
        // A range across rows: box the whole thing; an input method's
        // candidate window is happy with a box.
        Some(Bounds::from_corners(
            point(bounds.left(), top(start)),
            point(bounds.right(), bottom(end)),
        ))
    }

    fn character_index_for_point(
        &mut self,
        position: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let bounds = self.bounds?;
        if position.y < bounds.top() || position.y > bounds.bottom() {
            return None;
        }
        Some(to_utf16(self.text(), self.index_for_point(position)?))
    }
}
