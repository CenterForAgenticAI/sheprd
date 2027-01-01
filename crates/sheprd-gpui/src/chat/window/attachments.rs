//! Prompt file attachments for the chats a window shows: local paths, SSH
//! uploads, the file picker, and removing queued files.

use crate::window::update_here::UpdateHere as _;
use crate::{
    SheprdWindow,
    chat::{Route, chats::ChatInput},
    i18n::fl,
    multiline_input::FileKey,
};
use gpui::{App, Context, PathPromptOptions, Window};
use std::{path::PathBuf, sync::Arc};

impl crate::chat::chats::ChatPane {
    pub(in crate::chat) fn receive_files(
        &mut self,
        paths: Vec<PathBuf>,
        paste: Option<Arc<String>>,
        at: Option<usize>,
        cx: &mut App,
    ) {
        let before = self.attachments.clone();
        let dropped = at.map(|at| (at, paths.clone()));
        self.take_files(paths);
        // A file already attached is named again where it was dropped; one
        // there was no room for is not.
        let placed: Option<(_, Vec<_>)> = dropped.map(|(at, mut paths)| {
            paths.retain(|path| self.attachments.contains(path));
            (at, paths.into_iter().map(FileKey::Attached).collect())
        });
        let placed = placed.filter(|(_, files)| !files.is_empty());
        if let Some(((at, dropped), input)) = placed.zip(self.composer.as_ref()) {
            let names = self.file_names();
            let files = (before != self.attachments).then_some(before);
            input.update(cx, |field, cx| {
                field.place_markers(at, &dropped, names, files, cx);
            });
        } else if before != self.attachments
            && let Some(input) = &self.composer
        {
            let paste = paste.zip(self.attachments.last().map(PathBuf::as_path));
            input.update(cx, |field, cx| field.files_changed(before, paste, cx));
        }
        self.sync_markers(cx);
    }
}

impl SheprdWindow {
    /// Adds files to the next prompt of the chat over `pane_id`. A chat on
    /// an SSH host takes copies made there, since this machine's paths name
    /// nothing on that host.
    pub(crate) fn attach_chat_files(
        &mut self,
        pane_id: &str,
        paths: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.attach_chat_files_from(pane_id, paths, None, None, window, cx);
    }

    /// Adds files dropped on the chat to its next prompt and, when they fell
    /// on the draft's text, names them there, between the words they fell on.
    pub(crate) fn drop_files_in_chat(
        &mut self,
        pane_id: &str,
        paths: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // GPUI gives the drop's place as the window's mouse position.
        let at = self
            .chats
            .pane(pane_id)
            .and_then(|pane| pane.composer.as_ref())
            .and_then(|input| input.read(cx).drop_offset(window.mouse_position()));
        self.attach_chat_files_from(pane_id, paths, None, at, window, cx);
    }

    /// Adds files to the next prompt: pasted text saved as one (`paste`), or
    /// files dropped at `at` in the draft.
    pub(in crate::chat) fn attach_chat_files_from(
        &mut self,
        pane_id: &str,
        paths: Vec<PathBuf>,
        paste: Option<Arc<String>>,
        at: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .chats
            .pane(pane_id)
            .is_some_and(|pane| pane.input() != ChatInput::Composer)
        {
            return;
        }
        let host = match self.chats.pane(pane_id).map(|pane| &pane.target.route) {
            Some(Route::Remote(target)) => target.clone(),
            Some(Route::Ssh(host)) => sheprd_client::ConnectTarget::Ssh {
                target: host.clone(),
                session: String::new(),
            },
            Some(Route::Local) => {
                return self.add_chat_files(pane_id, paths, paste, at, window, cx);
            }
            None => return,
        };
        self.upload_chat_files(pane_id, host, paths, (paste, at), window, cx);
    }

    /// Adds paths, as the program will read them, to the next prompt,
    /// skipping ones already there and any past
    /// [`MAX_ATTACHMENTS`](sheprd_chat_protocol::MAX_ATTACHMENTS). Whether
    /// each exists is checked by the program when the prompt goes out.
    pub(in crate::chat) fn add_chat_files(
        &mut self,
        pane_id: &str,
        paths: Vec<PathBuf>,
        paste: Option<Arc<String>>,
        at: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(pane) = self.chats.pane_mut(pane_id) else {
            return;
        };
        if pane.input() != ChatInput::Composer {
            return;
        }
        pane.receive_files(paths, paste, at, cx);
        if let Some(input) = pane.composer.clone() {
            let focus = input.read(cx).focus.clone();
            window.focus(&focus, cx);
        }
        self.redraw_terminal(cx);
        cx.notify();
    }

    /// The system file dialog; the chosen files join the next prompt.
    pub(in crate::chat) fn browse_chat_files(
        &mut self,
        pane_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some(fl!("chat-files-attach").into()),
        });
        let pane_id = pane_id.to_owned();
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let _ = this.update_here(cx, |this, window, cx| {
                this.attach_chat_files(&pane_id, paths, window, cx);
            });
        })
        .detach();
    }

    /// Takes a file back off the next prompt.
    pub(in crate::chat) fn detach_chat_file(
        &mut self,
        pane_id: &str,
        index: usize,
        cx: &mut Context<Self>,
    ) {
        if let Some(pane) = self.chats.pane_mut(pane_id)
            && index < pane.attachments.len()
        {
            let files = pane.attachments.clone();
            pane.attachments.remove(index);
            if let Some(input) = &pane.composer {
                let names = pane.file_names();
                input.update(cx, |field, cx| field.detach_file(names, files, cx));
            }
            self.redraw_terminal(cx);
            cx.notify();
        }
    }
}
