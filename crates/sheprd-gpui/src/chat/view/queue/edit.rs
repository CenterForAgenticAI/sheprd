//! An independent field so edits never enter the shared composer draft.

use crate::{
    SheprdWindow,
    chat::{chats::ChatPane, view::queue::QueueView},
    config::corners,
    i18n::{Localize, fl},
    multiline_input::{Changed, MultilineInput},
};
use gpui::{prelude::*, *};
use sheprd_chat_protocol::{Command, CommandId, MAX_PROMPT_SIZE, Queued};

pub(super) struct Edit {
    pub(super) id: CommandId,
    token: CommandId,
    input: Entity<MultilineInput>,
    _typed: Subscription,
    saving: Option<CommandId>,
    error: Option<String>,
}

fn editable(row: &Queued) -> Option<CommandId> {
    row.edit_token
        .filter(|_| !row.steered && row.guest.is_none())
}

impl QueueView {
    pub(in crate::chat) fn focused(&self, window: &Window, cx: &App) -> bool {
        self.focus(cx).is_some_and(|focus| focus.is_focused(window))
    }

    pub(in crate::chat) fn focus(&self, cx: &App) -> Option<FocusHandle> {
        self.edit.as_ref().map(|edit| edit.input.focus_handle(cx))
    }
}

impl ChatPane {
    pub(in crate::chat) fn follow_queue_edit(&mut self) -> bool {
        let Some(edit) = &mut self.queue.edit else {
            return false;
        };
        let Some(result) = edit.saving.and_then(|id| self.session.take_ack(id)) else {
            return false;
        };
        if let Some(rejected) = result {
            edit.saving = None;
            edit.error = Some(rejected.localize());
        } else {
            self.queue.edit = None;
        }
        true
    }

    fn edit_row(&self, edit: &Edit) -> Option<&Queued> {
        let transcript = self.session.transcript();
        if transcript.read_only {
            return None;
        }
        transcript
            .queued
            .iter()
            .find(|row| row.id == edit.id && editable(row) == Some(edit.token))
    }
}

impl Edit {
    fn problem(&self, row: Option<&Queued>, cx: &App) -> Option<String> {
        let text = self.input.read(cx).text();
        if row.is_none() {
            Some(fl!("chat-queue-stale"))
        } else if text.trim_start().starts_with('/') {
            Some(fl!("chat-queue-slash"))
        } else if text.len() > MAX_PROMPT_SIZE {
            Some(fl!("chat-prompt-too-long"))
        } else {
            None
        }
    }

    fn can_save(&self, row: Option<&Queued>, cx: &App) -> bool {
        self.saving.is_none()
            && self.problem(row, cx).is_none()
            && row.is_some_and(|row| {
                let text = self.input.read(cx).text();
                text != row.text && (!text.trim().is_empty() || !row.attachments.is_empty())
            })
    }
}

impl SheprdWindow {
    pub(super) fn queue_edit_button(
        &self,
        chat: &ChatPane,
        index: usize,
        row: &Queued,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let token = editable(row)?;
        if chat.queue.edit.is_some() || chat.session.transcript().read_only {
            return None;
        }
        let id = row.id;
        let pane = chat.target.pane_id.clone();
        let hint = fl!("chat-queue-edit");
        Some(
            div()
                .id(("chat-queue-edit", index))
                .debug_selector(move || format!("chat-queue-edit-{index}"))
                .role(Role::Button)
                .aria_label(hint.clone())
                .tooltip(self.chat_hint(hint))
                .size(px(24.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(corners::SMALL))
                .cursor_pointer()
                .hover(|button| button.bg(rgb(self.theme.active)))
                .child(
                    svg()
                        .path("icons/pencil.svg")
                        .size(px(14.))
                        .text_color(rgb(self.theme.foreground)),
                )
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    this.start_queue_edit(&pane, id, token, window, cx);
                })),
        )
    }

    fn start_queue_edit(
        &mut self,
        pane: &str,
        id: CommandId,
        token: CommandId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let font = self.chat_font();
        let Some(chat) = self.chats.pane_mut(pane) else {
            return;
        };
        if chat.queue.edit.is_some() || chat.session.transcript().read_only {
            return;
        }
        let Some(row) = chat
            .session
            .transcript()
            .queued
            .iter()
            .find(|row| row.id == id && editable(row) == Some(token))
        else {
            return;
        };
        let input = cx.new(|cx| {
            let mut input = MultilineInput::new(cx);
            input.set_appearance(font, self.theme.clone(), cx);
            input.set_placeholder_with(|| fl!("chat-queue-edit"), cx);
            input.set_text_quiet(&row.text, cx);
            input.reset_history(true);
            input
        });
        let typed = cx.subscribe(&input, |_, _, _: &Changed, cx| cx.notify());
        chat.queue.open = None;
        chat.queue.edit = Some(Edit {
            id,
            token,
            input: input.clone(),
            _typed: typed,
            saving: None,
            error: None,
        });
        self.focus_chat(pane, window, cx);
        window.focus(&input.focus_handle(cx), cx);
        cx.notify();
    }

    fn finish_queue_edit(
        &mut self,
        pane: &str,
        save: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(chat) = self.chats.pane_mut(pane) else {
            return;
        };
        let Some(edit) = &chat.queue.edit else { return };
        if edit.saving.is_some() || edit.input.read(cx).is_composing() {
            return;
        }
        if save {
            let Some(row) = chat.edit_row(edit) else {
                return;
            };
            if !chat.attached() || !edit.can_save(Some(row), cx) {
                return;
            }
            let result = chat.send(Command::EditQueued {
                id: edit.id,
                edit_token: edit.token,
                text: edit.input.read(cx).text().to_owned(),
                keep: (0..row.attachments.len()).collect(),
                attachments: Vec::new(),
            });
            if let Some(edit) = &mut chat.queue.edit {
                match result {
                    Ok(id) => edit.saving = Some(id),
                    Err(error) => {
                        edit.error = Some(error.localize());
                        cx.notify();
                        return;
                    }
                }
            }
        } else {
            chat.queue.edit = None;
        }
        self.focus_chat(pane, window, cx);
        cx.notify();
    }

    pub(super) fn queue_editor(&self, chat: &ChatPane, cx: &mut Context<Self>) -> Option<Div> {
        let edit = chat.queue.edit.as_ref()?;
        let theme = &self.theme;
        let panel = div()
            .debug_selector(|| "chat-queue-editor".into())
            .flex()
            .flex_col()
            .gap(px(8.))
            .mx(px(12.))
            .mb(px(6.))
            .p(px(10.))
            .rounded(px(corners::CONTROL))
            .border_1()
            .border_color(rgb(theme.primary()))
            .bg(rgb(theme.surface));
        if edit.saving.is_some() {
            return Some(panel.child(fl!("chat-queue-saving")));
        }
        let row = chat.edit_row(edit);
        let enabled = chat.attached() && edit.can_save(row, cx);
        let note = edit
            .problem(row, cx)
            .or_else(|| edit.error.clone())
            .unwrap_or_else(|| {
                if !chat.attached() {
                    fl!("chat-reconnecting")
                } else if row.is_some_and(|row| row.held) {
                    fl!("chat-queue-held-note")
                } else {
                    fl!("chat-queue-edit-note")
                }
            });
        let keys = chat.target.pane_id.clone();
        let cancel = keys.clone();
        let save = keys.clone();
        let input = edit.input.clone();
        let button = |id: &'static str, label: String| {
            div()
                .id(id)
                .debug_selector(move || id.into())
                .role(Role::Button)
                .aria_label(label.clone())
                .flex_none()
                .px(px(10.))
                .py(px(4.))
                .rounded(px(corners::CONTROL))
                .cursor_pointer()
                .hover(|button| button.opacity(0.8))
                .child(label)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        };
        Some(
            panel
                .child(input.clone())
                .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                    let key = &event.keystroke;
                    if input.read(cx).is_composing() {
                        return;
                    }
                    if crate::actions::history_key(key) {
                        input.update(cx, |input, cx| {
                            input.restore(key.modifiers.shift, &mut Vec::new(), cx)
                        });
                    } else if key.key == "enter" && key.modifiers == Modifiers::shift() {
                        input.update(cx, |input, cx| input.paste("\n", cx));
                    } else if !event.is_held
                        && !key.modifiers.modified()
                        && matches!(key.key.as_str(), "enter" | "escape")
                    {
                        this.finish_queue_edit(&keys, key.key == "enter", window, cx);
                    } else {
                        return;
                    }
                    cx.stop_propagation();
                    window.prevent_default();
                }))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .text_size(self.chat_small_text())
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_color(rgb(theme.subtext()))
                                .child(note),
                        )
                        .child(
                            button("chat-queue-cancel", fl!("chat-queue-cancel"))
                                .bg(rgb(theme.active))
                                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                    cx.stop_propagation();
                                    this.finish_queue_edit(&cancel, false, window, cx);
                                })),
                        )
                        .child(
                            button("chat-queue-save", fl!("chat-queue-save"))
                                .bg(rgb(theme.primary()))
                                .text_color(rgb(theme.text_on(theme.primary())))
                                .when(!enabled, |b| b.opacity(0.45).cursor_default())
                                .when(enabled, |b| {
                                    b.on_click(cx.listener(
                                        move |this, _: &ClickEvent, window, cx| {
                                            cx.stop_propagation();
                                            this.finish_queue_edit(&save, true, window, cx);
                                        },
                                    ))
                                }),
                        ),
                ),
        )
    }
}
