//! Successful excerpt alerts. The phone can wrap the body, while the
//! title often fits only a few words beside the app icon and timestamp.

use super::{
    Chat, Kind, Notification,
    plain::verdict,
    triggers::{sentences, this_turn_entries, workspace_name},
};
use sheprd_chat_protocol::{
    Digest, EntryKind, Mark, ToolContent, ToolKind, ToolStatus, Transcript,
};

impl Notification {
    pub(super) fn finished(chat: &Chat<'_>, kind: Kind, task: &str, result: &str) -> Self {
        let mut title = workspace_name(chat.workspace);
        let task = sentences(task);
        let body = if !result.is_empty() {
            if title.is_empty() {
                title = task;
            }
            sentences(result)
        } else if !task.is_empty() && task != title {
            sentences(&format!("Task: {task}"))
        } else {
            "No summary provided".to_owned()
        };
        if title.is_empty() {
            title = sentences(&format!("{} finished", chat.agent));
        }
        Self::alert(chat, kind, title, body)
    }

    /// With the `update` that woke the turn over what its agent made of it,
    /// so the lock screen says why it alerts.
    pub(super) fn about(self, update: &Digest, result: &str) -> Self {
        let mark = match update.mark {
            Mark::Passed => "\u{2705} ",
            Mark::Failed => "\u{274c} ",
            Mark::Note => "",
        };
        let mut body = format!("{mark}{}", sentences(&update.text));
        if !result.is_empty() {
            body.push('\n');
            body.push_str(&sentences(result));
        }
        Self { body, ..self }
    }
}

/// Only a completed edit in this turn is evidence of a change. Keep the
/// file name, never a command, full path, or the contents of the diff.
pub(super) fn last_edit(before: &Transcript) -> String {
    this_turn_entries(before)
        .find_map(|kind| {
            let EntryKind::Tool(tool) = kind else {
                return None;
            };
            if tool.status != ToolStatus::Completed {
                return None;
            }
            let diff = tool.content.iter().rev().find_map(|content| match content {
                ToolContent::Diff { path, .. } => edited(path),
                _ => None,
            });
            // Codex reports the diff as text and keeps file paths in
            // locations. Reads and searches also carry locations.
            if diff.is_some() || tool.kind != ToolKind::Edit {
                return diff;
            }
            tool.locations.iter().rev().find_map(|path| edited(path))
        })
        .unwrap_or_default()
}

fn edited(path: &str) -> Option<String> {
    let name = path.rsplit(['/', '\\']).next()?;
    (!name.trim().is_empty() && !name.contains(char::is_control)).then(|| format!("Edited {name}"))
}

/// Only excerpt mode reads a terminal's final screen.
pub(crate) fn recapped(mut finished: Notification, recap: &str) -> Notification {
    if finished.kind == Kind::TerminalDone {
        let result = verdict(recap);
        if !result.is_empty() {
            finished.body = sentences(&result);
        }
    }
    finished
}
