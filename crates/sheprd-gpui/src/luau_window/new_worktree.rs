//! The new worktree dialog `mods/new_worktree` draws: whether the layout
//! mounts it, and what it sends `provider:sheprd` as the user edits.
//!
//! The mod sends `{ new_worktree = what, ... }`: `name`, `branch` and
//! `prompt` with the text as `value`; `host` with its `id`; `base` with the
//! row's `index` from the state; `backend` and `landing` with the `key` the
//! state lists; `tab` with its `key`; and `more_hosts`, `base_list`,
//! `submit` and `cancel` alone.

use crate::embed::{Action, NewWorktreeEdit};
use moonframe::Data;

/// The mod's name, which a layout mounts with `ui.mount "new_worktree"`.
const MOD: &str = "new_worktree";

/// Whether the layout draws the dialog's form. The stock layout mounts its
/// mod; a copy of `main.luau` the user keeps under `~/.config/sheprd` may
/// predate it, and the window then draws its own form rather than none.
/// Reads that file, so call it before the event loop.
pub(super) fn layout_draws() -> bool {
    let Ok(root) = sheprd_client::local_path::config_root() else {
        return true;
    };
    let copy = root
        .join(sheprd_client::local_path::CONFIG_DIR_NAME)
        .join("main.luau");
    match std::fs::read_to_string(copy) {
        Ok(text) => mounts(&text),
        // No copy: the stock layout, which mounts it.
        Err(_) => true,
    }
}

/// Whether `layout` mounts the dialog's mod.
fn mounts(layout: &str) -> bool {
    layout.contains(&format!("\"{MOD}\""))
}

/// The edit a message from the mod asks for, if it is one.
pub(super) fn action(message: &Data) -> Option<Action> {
    let what = message.get(MOD).and_then(Data::as_str)?;
    let text = |key: &str| message.get(key).and_then(Data::as_str).map(str::to_owned);
    let edit = match what {
        "name" => NewWorktreeEdit::Name(text("value")?),
        "branch" => NewWorktreeEdit::Branch(text("value")?),
        "prompt" => NewWorktreeEdit::Prompt(text("value")?),
        "host" => NewWorktreeEdit::Host(text("id")?),
        "more_hosts" => NewWorktreeEdit::MoreHosts,
        "base_list" => NewWorktreeEdit::BaseList,
        "base" => {
            let index = message.get("index").and_then(Data::as_f64)?;
            if index < 0.0 || index.fract() != 0.0 {
                return None;
            }
            NewWorktreeEdit::Base(index as usize)
        }
        "backend" => NewWorktreeEdit::Backend(text("key")?),
        "landing" => NewWorktreeEdit::Landing(text("key")?),
        "tab" => NewWorktreeEdit::Tab(text("key")?),
        "submit" => NewWorktreeEdit::Submit,
        "cancel" => NewWorktreeEdit::Cancel,
        _ => return None,
    };
    Some(Action::NewWorktree(edit))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_layout_copy_without_the_mod_keeps_the_windows_form() {
        assert!(mounts("ui.mount \"new_worktree\""));
        assert!(!mounts("ui.mount \"worktrees\""));
    }
}
