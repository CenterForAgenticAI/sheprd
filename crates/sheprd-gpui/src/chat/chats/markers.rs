//! The markers a prompt's text names its files by (`[shot.png]`), kept in
//! step with the files: attached ones first, then those being copied.

use super::ChatPane;
use crate::multiline_input::{FileKey, Names};
use gpui::App;
use sheprd_chat_protocol::{Attachment, file_markers};

impl ChatPane {
    /// Each file with its marker, as the program will read them once the
    /// copies have joined.
    pub(in crate::chat) fn file_names(&self) -> Names {
        if self.attachments.is_empty() && self.uploads.is_empty() {
            return Names::default();
        }
        let attached: Vec<_> = self
            .attachments
            .iter()
            .map(|path| Attachment {
                path: path.to_string_lossy().into_owned(),
            })
            .collect();
        let copying = self.uploads.iter().flat_map(|upload| upload.files());
        let markers = file_markers(
            attached
                .iter()
                .map(Attachment::name)
                .chain(copying.map(|(name, _)| name)),
        );
        let copying = self
            .uploads
            .iter()
            .flat_map(|upload| (0..upload.len()).map(|index| FileKey::Copying(upload.id(), index)));
        self.attachments
            .iter()
            .cloned()
            .map(FileKey::Attached)
            .chain(copying)
            .zip(markers)
            .collect()
    }

    /// Tells the composer the names of the files, for its text to follow.
    pub(in crate::chat) fn sync_markers(&self, cx: &mut App) {
        if let Some(input) = &self.composer {
            let names = self.file_names();
            input.update(cx, |field, cx| field.set_names(names, cx));
        }
    }

    /// Undoes the last change to the draft and its files, or makes it again.
    pub(in crate::chat) fn restore_draft(&mut self, redo: bool, cx: &mut App) {
        if let Some(input) = &self.composer {
            input.update(cx, |input, cx| {
                input.restore(redo, &mut self.attachments, cx)
            });
            self.sync_markers(cx);
        }
    }
}
