//! Which file each marker in a draft (`[shot.png]`) stands for. A marker
//! alone can't tell: `[a.png]` names another file once the first of that
//! name is gone. The draft and each step of its history keep the names they
//! were written with, and are rewritten from those to the prompt's own.

use crate::text_editing::Editing;
use std::{path::PathBuf, sync::Arc};

/// A file of the prompt, the same however its marker changes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum FileKey {
    Attached(PathBuf),
    /// One still on its way to the chat's host: the batch it is in, and its
    /// place there.
    Copying(u64, usize),
}

/// The prompt's files in the order they go out, each with its marker.
pub(crate) type Names = Arc<[(FileKey, String)]>;

/// The marker of `file` in `names`.
pub(super) fn marker<'a>(names: &'a Names, file: &FileKey) -> Option<&'a str> {
    names
        .iter()
        .find(|(key, _)| key == file)
        .map(|(_, marker)| marker.as_str())
}

/// Makes the files `names` has of the batch `batch` go by their `paths`.
pub(super) fn arrived(names: &mut Names, batch: u64, paths: &[PathBuf]) {
    let place = |file: &FileKey| match file {
        FileKey::Copying(of, index) if *of == batch => paths.get(*index),
        _ => None,
    };
    if names.iter().any(|(file, _)| place(file).is_some()) {
        *names = names
            .iter()
            .map(|(file, marker)| {
                let file = place(file)
                    .map_or_else(|| file.clone(), |path| FileKey::Attached(path.clone()));
                (file, marker.clone())
            })
            .collect();
    }
}

/// `edit`, whose text names files as in `from`, as it reads with `to`: every
/// marker is renamed at once, so two can trade names, or goes with its file,
/// and the selection stays on the same words. `None` when nothing changes.
pub(super) fn rewrite(edit: &Editing, from: &Names, to: &Names) -> Option<Editing> {
    let text = edit.text.as_str();
    let mut out = String::with_capacity(text.len());
    let (mut anchor, mut cursor) = (edit.anchor, edit.cursor);
    let mut copied = 0;
    let mut next = 0;
    let mut changed = false;
    while let Some(start) = text[next..].find('[').map(|found| next + found) {
        let Some((file, old)) = from
            .iter()
            .find(|(_, old)| text[start..].starts_with(old.as_str()))
        else {
            next = start + 1;
            continue;
        };
        let mut end = start + old.len();
        next = end;
        let new = marker(to, file);
        if new == Some(old.as_str()) {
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
        let new = new.unwrap_or_default();
        for (was, now) in [(edit.anchor, &mut anchor), (edit.cursor, &mut cursor)] {
            if was > start {
                // Inside the marker counts as after it.
                *now = out.len() + new.len() + was.saturating_sub(end);
            }
        }
        out.push_str(new);
        copied = end;
        next = end;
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
