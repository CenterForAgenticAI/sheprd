//! Per-composer undo. Ordinary edits swap just the field. Only operations
//! that also changed attachments swap the file list, in the same step.

use super::names::{Names, arrived, rewrite};
use crate::text_editing::{Editing, Newlines};
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{Arc, Weak},
    time::{Duration, Instant},
};

const MAX_STEPS: usize = 100;
pub(crate) const MAX_HISTORY_BYTES: usize = 4 * 1024 * 1024;
const TYPING_PAUSE: Duration = Duration::from_secs(1);

enum Draft {
    Unchanged,
    Restore(Editing),
    // The upload owns the text. Cancellation or failure leaves no undo action.
    Pending(Editing, Weak<String>),
    // Defer normalizing and scanning a large paste for grapheme
    // boundaries until someone actually asks to edit it inline.
    Inline(Editing, String),
}

struct Snapshot {
    draft: Draft,
    files: Option<Vec<PathBuf>>,
    /// What `draft` names the prompt's files by.
    names: Names,
    /// The drop this step takes back, while its files are being copied.
    drop: Option<DropId>,
}

/// A drop whose files join the prompt later.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct DropId(u64);

impl Snapshot {
    fn bytes(&self) -> usize {
        let text = match &self.draft {
            Draft::Unchanged => 0,
            Draft::Restore(edit) | Draft::Pending(edit, _) => edit.text.len(),
            Draft::Inline(edit, paste) => edit.text.len() + paste.len(),
        };
        text + self
            .files
            .iter()
            .flatten()
            .map(|p| p.as_os_str().len())
            .sum::<usize>()
    }
}

#[derive(Default)]
struct Stack {
    steps: VecDeque<Snapshot>,
    bytes: usize,
}

impl Stack {
    fn push(&mut self, step: Snapshot) {
        self.bytes += step.bytes();
        self.steps.push_back(step);
        self.trim();
    }

    fn trim(&mut self) {
        while self.bytes > MAX_HISTORY_BYTES || self.steps.len() > MAX_STEPS {
            if let Some(oldest) = self.steps.pop_front() {
                self.bytes -= oldest.bytes();
            }
        }
    }

    fn pop(&mut self) -> Option<Snapshot> {
        while let Some(step) = self.steps.pop_back() {
            self.bytes -= step.bytes();
            if !matches!(step.draft, Draft::Pending(..)) {
                return Some(step);
            }
        }
        None
    }
}

#[derive(Default)]
pub(super) struct History {
    /// What the text names the prompt's files by.
    pub(super) names: Names,
    undo: Stack,
    redo: Stack,
    typing: Option<(usize, Instant)>,
    drops: u64,
}

impl History {
    pub(super) fn break_run(&mut self) {
        self.typing = None;
    }

    /// A native input method updates the marked range repeatedly. Capture
    /// only the state before its first update, never an intermediate clause.
    pub(super) fn apply(
        &mut self,
        edit: &mut Editing,
        typing: bool,
        now: Instant,
        change: impl FnOnce(&mut Editing) -> bool,
    ) -> bool {
        let continues = typing
            && edit.selection().is_empty()
            && self.typing.is_some_and(|(at, when)| {
                at == edit.cursor && now.duration_since(when) < TYPING_PAUSE
            });
        let before = (edit.marked.is_none() && !continues).then(|| edit.clone());
        let changed = change(edit);
        if (changed || edit.marked.is_some())
            && let Some(before) = before
        {
            self.record(before, None);
        }
        self.typing = (typing && changed).then_some((edit.cursor, now));
        changed
    }

    pub(super) fn record(&mut self, edit: Editing, files: Option<Vec<PathBuf>>) {
        self.break_run();
        self.redo = Stack::default();
        self.undo.push(Snapshot {
            draft: Draft::Restore(edit),
            files,
            names: self.names.clone(),
            drop: None,
        });
    }

    /// Records a drop whose files are still to come, and names it for
    /// [`Self::join_drop`].
    pub(super) fn record_drop(&mut self, edit: Editing) -> DropId {
        self.drops += 1;
        let drop = DropId(self.drops);
        self.record(edit, None);
        if let Some(step) = self.undo.steps.back_mut() {
            step.drop = Some(drop);
        }
        drop
    }

    /// The files of `drop` joined the prompt as `added`: one undo takes back
    /// both. Expects the step [`Self::files_changed`] just made for them,
    /// which this replaces.
    pub(super) fn join_drop(&mut self, drop: DropId, added: &[PathBuf]) {
        let stack = &mut self.undo;
        // Undone meanwhile, or too old to be kept.
        let Some(index) = stack.steps.iter().position(|step| step.drop == Some(drop)) else {
            return;
        };
        stack.steps[index].drop = None;
        let fits = stack
            .steps
            .range(index..)
            .filter_map(|step| step.files.as_ref())
            .all(|files| files.len() + added.len() <= sheprd_chat_protocol::MAX_ATTACHMENTS);
        if !added.is_empty()
            && fits
            && stack.steps.len() > index + 1
            && let Some(joined) = stack
                .steps
                .pop_back_if(|step| matches!(step.draft, Draft::Unchanged) && step.files.is_some())
        {
            // What the prompt held at the drop: what the first change of
            // files since then started from, or this one.
            let mut before = joined.files;
            for files in stack
                .steps
                .range_mut(index + 1..)
                .rev()
                .filter_map(|step| step.files.as_mut())
            {
                before = Some(files.clone());
                files.extend_from_slice(added);
            }
            stack.steps[index].files = before;
        }
        stack.bytes = stack.steps.iter().map(Snapshot::bytes).sum();
        stack.trim();
    }

    /// Writes `edit` with `names` from here on, which `waited` for the input
    /// method to be done; whether that changed it.
    pub(super) fn rename(&mut self, edit: &mut Editing, names: Names, waited: bool) -> bool {
        let old = std::mem::replace(&mut self.names, names);
        let Some(renamed) = rewrite(edit, &old, &self.names) else {
            return false;
        };
        let before = std::mem::replace(edit, renamed);
        // Files that changed during a composition left the text to it. Now
        // that it is written, undoing them brings back what it read.
        let since = self.undo.steps.iter_mut().rev();
        for step in since.take_while(|step| waited && matches!(step.draft, Draft::Unchanged)) {
            step.draft = Draft::Restore(before.clone());
            step.names = old.clone();
            self.undo.bytes += before.text.len();
        }
        self.undo.trim();
        true
    }

    /// The files of the batch `batch` go by `paths` from here on.
    pub(super) fn copies_arrived(&mut self, batch: u64, paths: &[PathBuf]) {
        arrived(&mut self.names, batch, paths);
        for step in self.undo.steps.iter_mut().chain(&mut self.redo.steps) {
            arrived(&mut step.names, batch, paths);
        }
    }

    /// Reserve the paste's place before the save starts. The next edit
    /// (including an IME composition) must get its own undo step.
    pub(super) fn begin_paste(&mut self, edit: &Editing, text: &Arc<String>) {
        self.break_run();
        let stack = &mut self.undo;
        stack
            .steps
            .retain(|step| !matches!(&step.draft, Draft::Pending(_, id) if id.strong_count() == 0));
        stack.bytes = stack.steps.iter().map(Snapshot::bytes).sum();
        // If composition already started, place the paste immediately
        // before it, using the last committed selection.
        let (index, edit, names) = if edit.marked.is_some() {
            let Some(before) =
                stack
                    .steps
                    .iter()
                    .enumerate()
                    .rev()
                    .find_map(|(i, step)| match &step.draft {
                        Draft::Restore(edit) => Some((i, edit, step.names.clone())),
                        _ => None,
                    })
            else {
                return;
            };
            before
        } else {
            (stack.steps.len(), edit, self.names.clone())
        };
        if edit.text.len() * 2 + text.len() <= MAX_HISTORY_BYTES {
            stack.bytes += edit.text.len();
            stack.steps.insert(
                index,
                Snapshot {
                    draft: Draft::Pending(edit.clone(), Arc::downgrade(text)),
                    files: None,
                    names,
                    drop: None,
                },
            );
            stack.trim();
        }
    }

    pub(super) fn files_changed(
        &mut self,
        files: Vec<PathBuf>,
        paste: Option<(Arc<String>, &Path)>,
    ) {
        self.break_run();
        self.redo = Stack::default();
        if let Some((text, path)) = paste
            && self.finish_paste(text, path, &files)
        {
            return;
        }
        // A file can arrive mid-composition. Swap only files, never
        // capture the input method's unfinished text or selection.
        self.undo.push(Snapshot {
            draft: Draft::Unchanged,
            files: Some(files),
            names: self.names.clone(),
            drop: None,
        });
    }

    fn finish_paste(&mut self, text: Arc<String>, path: &Path, files: &[PathBuf]) -> bool {
        let id = Arc::downgrade(&text);
        let stack = &mut self.undo;
        let Some(index) = stack.steps.iter().position(
            |step| matches!(&step.draft, Draft::Pending(_, pending) if pending.ptr_eq(&id)),
        ) else {
            // Undo crossed the paste, or the bounded history evicted it.
            return false;
        };
        let Some(slot) = stack.steps.remove(index) else {
            return false;
        };
        stack.bytes -= slot.bytes();
        let Draft::Pending(edit, _) = slot.draft else {
            return false;
        };
        // Later file snapshots were taken while the paste was in flight.
        // They need the new path too, until undo reaches this conversion.
        let mut before = files;
        let mut needed = 2 * edit.text.len() + text.len();
        for step in stack.steps.range(index..).rev() {
            needed += step.bytes();
            if let Some(list) = &step.files {
                if list.len() >= sheprd_chat_protocol::MAX_ATTACHMENTS
                    || list.iter().any(|p| p == path)
                {
                    return false;
                }
                before = list;
                needed += path.as_os_str().len();
            }
        }
        needed += before.iter().map(|p| p.as_os_str().len()).sum::<usize>();
        if needed > MAX_HISTORY_BYTES || stack.steps.len() - index + 2 > MAX_STEPS {
            return false;
        }
        let inline = Snapshot {
            draft: Draft::Inline(edit.clone(), Arc::unwrap_or_clone(text)),
            files: Some(before.to_vec()),
            names: slot.names.clone(),
            drop: None,
        };
        for list in stack
            .steps
            .range_mut(index..)
            .filter_map(|s| s.files.as_mut())
        {
            list.push(path.to_owned());
        }
        stack.steps.insert(
            index,
            Snapshot {
                draft: Draft::Restore(edit),
                files: None,
                names: slot.names,
                drop: None,
            },
        );
        stack.steps.insert(index + 1, inline);
        stack.bytes = stack.steps.iter().map(Snapshot::bytes).sum();
        stack.trim();
        true
    }

    pub(super) fn available(&self, redo: bool) -> bool {
        let stack = if redo { &self.redo } else { &self.undo };
        stack
            .steps
            .iter()
            .any(|step| !matches!(step.draft, Draft::Pending(..)))
    }

    pub(super) fn restore(
        &mut self,
        redo: bool,
        edit: &mut Editing,
        files: &mut Vec<PathBuf>,
    ) -> bool {
        self.break_run();
        let (from, to) = if redo {
            (&mut self.redo, &mut self.undo)
        } else {
            (&mut self.undo, &mut self.redo)
        };
        let Some(step) = from.pop() else { return false };
        // Files alone leave the text, and so what it was written with.
        let names = match step.draft {
            Draft::Unchanged => self.names.clone(),
            _ => std::mem::replace(&mut self.names, step.names),
        };
        let draft = match step.draft {
            Draft::Unchanged => Draft::Unchanged,
            Draft::Restore(old) => Draft::Restore(std::mem::replace(edit, old)),
            Draft::Inline(mut old, text) => {
                old.replace(None, &text, false, None, Newlines::Keep);
                Draft::Restore(std::mem::replace(edit, old))
            }
            Draft::Pending(..) => return false,
        };
        to.push(Snapshot {
            draft,
            files: step.files.map(|old| std::mem::replace(files, old)),
            names,
            // A drop taken back and made again still waits for its files.
            drop: step.drop,
        });
        true
    }
}

#[cfg(test)]
mod tests;
