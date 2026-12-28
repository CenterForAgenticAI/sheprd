//! The markers a prompt's text names its files by (`[shot.png]`), kept in
//! step with the files: attached ones first, then those being copied.

use super::ChatPane;
use crate::multiline_input::{DropId, Renamed};
use gpui::App;
use sheprd_chat_protocol::{Attachment, file_markers};
use std::{ops::Range, path::PathBuf};

impl ChatPane {
    /// Each file's marker, as the program will read them once the copies
    /// have joined.
    pub(in crate::chat) fn file_markers(&self) -> Vec<String> {
        if self.attachments.is_empty() && self.uploads.is_empty() {
            return Vec::new();
        }
        let attached: Vec<_> = self
            .attachments
            .iter()
            .map(|path| Attachment {
                path: path.to_string_lossy().into_owned(),
            })
            .collect();
        let copying = self.uploads.iter().flat_map(|upload| upload.files());
        file_markers(
            attached
                .iter()
                .map(Attachment::name)
                .chain(copying.map(|(name, _)| name)),
        )
    }

    /// Tells the composer which markers to tint.
    pub(in crate::chat) fn sync_markers(&self, cx: &mut App) {
        let Some(input) = &self.composer else { return };
        let markers = self.file_markers();
        if input.read(cx).markers() != markers {
            input.update(cx, |field, cx| field.set_markers(markers, cx));
        }
    }

    /// Rewrites the draft after its files changed from those of `before`:
    /// the files at `moved` went to `to`, or away. `files` is the attachment
    /// list before, when this is a step to undo; `drop` is the drop that put
    /// the moved ones in the text, when they were still to come.
    pub(in crate::chat) fn markers_moved(
        &mut self,
        before: Vec<String>,
        moved: Range<usize>,
        to: Option<usize>,
        files: Option<Vec<PathBuf>>,
        drop: Option<DropId>,
        cx: &mut App,
    ) {
        let Some(input) = &self.composer else { return };
        let after = self.file_markers();
        let renamed: Vec<Renamed> = before
            .into_iter()
            .enumerate()
            .map(|(index, marker)| {
                let place = place_after(index, &moved, to);
                (marker, place.and_then(|place| after.get(place).cloned()))
            })
            .collect();
        let added = match (to, moved.len()) {
            (Some(to), count) => self.attachments.get(to..to + count).unwrap_or_default(),
            (None, _) => &[],
        };
        input.update(cx, |field, cx| {
            if let Some(drop) = drop {
                field.settle_drop(drop, &renamed, added);
            }
            field.rename_markers(&renamed, files, cx);
        });
        self.sync_markers(cx);
    }
}

/// Where the file at `index` is once those at `moved` went to `to`.
fn place_after(index: usize, moved: &Range<usize>, to: Option<usize>) -> Option<usize> {
    if moved.contains(&index) {
        return to.map(|to| to + index - moved.start);
    }
    let rest = if index < moved.start {
        index
    } else {
        index - moved.len()
    };
    Some(match to {
        Some(to) if rest >= to => rest + moved.len(),
        _ => rest,
    })
}

#[cfg(test)]
mod tests {
    use super::place_after;

    #[test]
    fn files_keep_their_place_around_the_ones_that_moved() {
        // Of [a, b, c, d], c and d finish copying before b does.
        let places: Vec<_> = (0..4)
            .map(|index| place_after(index, &(2..4), Some(1)))
            .collect();
        assert_eq!(places, [Some(0), Some(3), Some(1), Some(2)]);
        // b is taken off.
        let places: Vec<_> = (0..4)
            .map(|index| place_after(index, &(1..2), None))
            .collect();
        assert_eq!(places, [Some(0), None, Some(1), Some(2)]);
    }
}
