//! An independent field so edits never enter the shared composer draft.

use crate::{
    SheprdWindow,
    chat::{chats::ChatPane, view::queue::QueueView},
    config::{FontConfig, Theme, corners},
    i18n::{Localize, fl},
    multiline_input::{Changed, MultilineInput},
};
use gpui::{prelude::*, *};
use sheprd_chat_protocol::{Command, CommandId, MAX_PROMPT_SIZE, Queued};

pub(super) struct Edit {
    pub(super) id: CommandId,
    pub(super) viewport: ScrollHandle,
    token: CommandId,
    input: Entity<MultilineInput>,
    _typed: Subscription,
    state: State,
}

enum State {
    Editing,
    Failed(String),
    Saving {
        command: CommandId,
        text: SharedString,
    },
}

#[derive(Clone, Copy)]
enum Action {
    Save,
    Cancel,
}

#[derive(PartialEq, Eq)]
enum Validation {
    Ready,
    Unchanged,
    Empty,
    Stale,
    Slash,
    TooLong,
}

fn editable(row: &Queued) -> Option<CommandId> {
    row.edit_token
        .filter(|_| !row.steered && row.guest.is_none())
}

impl QueueView {
    pub(in crate::chat) fn sync_appearance(&self, font: &FontConfig, theme: &Theme, cx: &mut App) {
        if let Some(edit) = &self.edit
            && !edit.input.read(cx).presentation_matches(font, theme, None)
        {
            edit.input.update(cx, |input, cx| {
                input.set_appearance(font.clone(), theme.clone(), cx)
            });
        }
    }

    pub(crate) fn focused(&self, window: &Window, cx: &App) -> bool {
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
        let State::Saving { command, .. } = edit.state else {
            return false;
        };
        match self.session.take_ack(command) {
            None => return false,
            Some(Some(rejected)) => edit.state = State::Failed(rejected.localize()),
            Some(None) => self.queue.edit = None,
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
    fn validate(&self, row: Option<&Queued>, cx: &App) -> Validation {
        let Some(row) = row else {
            return Validation::Stale;
        };
        let text = self.input.read(cx).text();
        if text.len() > MAX_PROMPT_SIZE {
            return Validation::TooLong;
        }
        let trimmed = text.trim_start();
        if trimmed.starts_with('/') {
            return Validation::Slash;
        }
        if trimmed.is_empty() && row.attachments.is_empty() {
            return Validation::Empty;
        }
        if text == row.text {
            return Validation::Unchanged;
        }
        Validation::Ready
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
        let target = chat.target.clone();
        let typed = cx.subscribe(&input, move |this, _, _: &Changed, cx| {
            if let Some(chat) = this.chats.at_mut(&target)
                && let Some(edit) = &mut chat.queue.edit
                && matches!(edit.state, State::Failed(_))
            {
                edit.state = State::Editing;
            }
            cx.notify();
        });
        chat.queue.open = None;
        let viewport = ScrollHandle::new();
        viewport.scroll_to_bottom();
        chat.queue.edit = Some(Edit {
            id,
            viewport,
            token,
            input: input.clone(),
            _typed: typed,
            state: State::Editing,
        });
        self.focus_chat(pane, window, cx);
        window.focus(&input.focus_handle(cx), cx);
        cx.notify();
    }

    fn finish_queue_edit(
        &mut self,
        pane: &str,
        action: Action,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(chat) = self.chats.pane_mut(pane) else {
            return;
        };
        let Some(edit) = &chat.queue.edit else { return };
        if matches!(edit.state, State::Saving { .. }) || edit.input.read(cx).is_composing() {
            return;
        }
        if matches!(action, Action::Save) {
            let Some(row) = chat.edit_row(edit) else {
                return;
            };
            if !chat.attached() || edit.validate(Some(row), cx) != Validation::Ready {
                return;
            }
            let command = Command::EditQueued {
                id: edit.id,
                edit_token: edit.token,
                text: edit.input.read(cx).text().to_owned(),
                keep: (0..row.attachments.len()).collect(),
                attachments: Vec::new(),
            };
            let result = crate::day_journal::send_chat(chat, command);
            if let Some(edit) = &mut chat.queue.edit {
                match result {
                    Ok(command) => {
                        edit.state = State::Saving {
                            command,
                            text: edit.input.read(cx).text().to_owned().into(),
                        }
                    }
                    Err(error) => {
                        edit.state = State::Failed(error.localize());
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
        if let State::Saving { text, .. } = &edit.state {
            let status = if chat.attached() {
                fl!("chat-queue-saving")
            } else {
                fl!("chat-queue-unconfirmed")
            };
            let copy = self
                .chat_copy_button(
                    "chat-queue-copy-edit",
                    "chat-queue-copy-edit".into(),
                    text.clone(),
                    fl!("chat-copy-message-done"),
                    cx,
                )
                .role(Role::Button)
                .aria_label(fl!("chat-copy"))
                .px(px(10.))
                .py(px(4.))
                .rounded(px(corners::CONTROL))
                .bg(rgb(theme.active))
                .child(fl!("chat-copy"));
            return Some(
                panel
                    .child(
                        div()
                            .id("chat-queue-revision")
                            .max_h(px(120.))
                            .overflow_y_scroll()
                            .child(crate::chat::view::queue::whole(text)),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .text_size(self.chat_small_text())
                            .child(div().flex_1().min_w_0().child(status))
                            .children((!text.is_empty()).then_some(copy)),
                    ),
            );
        }
        let row = chat.edit_row(edit);
        let validation = edit.validate(row, cx);
        let enabled = chat.attached() && validation == Validation::Ready;
        let note = match validation {
            Validation::Stale => fl!("chat-queue-stale"),
            Validation::Slash => fl!("chat-queue-slash"),
            Validation::TooLong => fl!("chat-prompt-too-long"),
            _ => match &edit.state {
                State::Failed(error) => error.clone(),
                _ if !chat.attached() => fl!("chat-reconnecting"),
                _ if row.is_some_and(|row| row.held) => fl!("chat-queue-held-note"),
                _ => fl!("chat-queue-edit-note"),
            },
        };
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
        let history = input.clone();
        let panel = Self::chat_history_field(
            panel,
            &input,
            move |_, redo, cx| {
                if history.read(cx).is_composing() {
                    return false;
                }
                history.update(cx, |input, cx| input.restore(redo, &mut Vec::new(), cx));
                true
            },
            cx,
        );
        Some(
            panel
                .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                    let key = &event.keystroke;
                    if input.read(cx).is_composing() {
                        return;
                    }
                    if key.key == "enter" && key.modifiers == Modifiers::shift() {
                        input.update(cx, |input, cx| input.paste("\n", cx));
                    } else if !event.is_held
                        && !key.modifiers.modified()
                        && matches!(key.key.as_str(), "enter" | "escape")
                    {
                        let action = if key.key == "enter" {
                            Action::Save
                        } else {
                            Action::Cancel
                        };
                        this.finish_queue_edit(&keys, action, window, cx);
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
                                .when(matches!(edit.state, State::Failed(_)), |note| {
                                    note.debug_selector(|| "chat-queue-error".into())
                                })
                                .child(note),
                        )
                        .child(
                            button("chat-queue-cancel", fl!("chat-queue-cancel"))
                                .bg(rgb(theme.active))
                                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                    cx.stop_propagation();
                                    this.finish_queue_edit(&cancel, Action::Cancel, window, cx);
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
                                            this.finish_queue_edit(&save, Action::Save, window, cx);
                                        },
                                    ))
                                }),
                        ),
                ),
        )
    }
}
