//! Writing one text shortcut: its title, what picking it does
//! ([`Action`]), and the text, prompt, or command that goes with it.
// i18n: migrated
mod once;

use super::{SettingsWindow, no_room_for, ui};
use crate::{
    config::corners,
    i18n::fl,
    multiline_input::MultilineInput,
    search_input::SearchInput,
    settings_window::inputs::DropdownField,
    text_shortcuts::{
        self, Store,
        action::{Action, NewChat, OncePrompt},
        approved::Approved,
    },
};
use gpui::{prelude::*, *};
use sheprd_chat_protocol::{Agent, Once, OnceContext};
use sheprd_remote_control::control::shortcuts::{MAX_SHORTCUTS, MAX_TEXT_CHARS, TextShortcut};

/// What the shortcut being written does once picked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Send,
    Chat,
    Run,
}

/// Why what is written cannot be saved, when there is something to say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Invalid {
    Blank,
    Command,
    Prompt,
    /// Another agent answers, and none is named.
    Nobody,
    /// A prompt another agent answers that cannot be written as a command.
    Once,
    /// Text to send that would run instead, as it starts like a command.
    Runs,
}

/// One shortcut, while it is written.
pub(super) struct Editing {
    pub(super) id: String,
    kind: Kind,
    /// Another agent answers what [`Kind::Send`] sends, seeing this much.
    once: Option<OnceContext>,
    /// The agent of the new chat, or of the one prompt, else the one of the
    /// chat it is picked in.
    agent: Option<Agent>,
    model: Entity<SearchInput>,
    /// Kept from a command that says so; the form does not offer it.
    muted: bool,
    title: Entity<SearchInput>,
    pub(super) text: Entity<MultilineInput>,
    _typing: [Subscription; 2],
}

impl Editing {
    /// The shortcut's text as it is saved.
    fn written(&self, cx: &App) -> Result<String, Invalid> {
        let text = self.text.read(cx).text();
        let blank = text.trim().is_empty();
        let model = self.model.read(cx).text().trim();
        let model = (!model.is_empty()).then(|| model.to_owned());
        let action = match (self.kind, self.once) {
            (Kind::Send, _) if blank => return Err(Invalid::Blank),
            (Kind::Send, Some(context)) => {
                let once = Once {
                    agent: self.agent,
                    model,
                    context,
                };
                if !once.is_valid() {
                    return Err(Invalid::Nobody);
                }
                Action::Once(OncePrompt {
                    once,
                    prompt: text.trim().to_owned(),
                })
            }
            (Kind::Send, None) if Action::of(text) != Action::Send => return Err(Invalid::Runs),
            (Kind::Send, None) => return Ok(text.to_owned()),
            (Kind::Run, _) if blank => return Err(Invalid::Blank),
            (Kind::Run, _) => Action::Run(text.trim().to_owned()),
            (Kind::Chat, _) => Action::Chat(NewChat {
                agent: self.agent,
                model,
                prompt: (!blank).then(|| text.trim().to_owned()),
                muted: self.muted && !blank,
            }),
        };
        let invalid = match action {
            Action::Run(_) => Invalid::Command,
            Action::Once(_) => Invalid::Once,
            _ => Invalid::Prompt,
        };
        let text = action.text().ok_or(invalid)?;
        // A command may itself be one Sheprd acts on, which reads back as
        // that.
        let same = match (&action, Action::of(&text)) {
            (Action::Run(_), Action::Run(_) | Action::Chat(_) | Action::Once(_)) => true,
            (Action::Chat(chat), Action::Chat(read)) => *chat == read,
            (Action::Once(once), Action::Once(read)) => *once == read,
            _ => false,
        };
        same.then_some(text).ok_or(invalid)
    }
}

impl SettingsWindow {
    /// Starts writing `shortcut`, or a new one.
    pub(super) fn edit_text_shortcut(
        &mut self,
        shortcut: Option<TextShortcut>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let shortcut = shortcut.unwrap_or_else(|| TextShortcut {
            id: text_shortcuts::new_id(),
            title: String::new(),
            text: String::new(),
            uses: 0,
            pinned: false,
        });
        let mut once = None;
        let (kind, chat, body) = match Action::of(&shortcut.text) {
            Action::Send => (Kind::Send, NewChat::default(), shortcut.text),
            // As a command, it says why it cannot be saved as it is.
            Action::Refused => {
                let line = shortcut.text.trim().trim_start_matches("$ ");
                (Kind::Run, NewChat::default(), line.to_owned())
            }
            Action::Run(line) => (Kind::Run, NewChat::default(), line),
            Action::Once(OncePrompt { once: by, prompt }) => {
                once = Some(by.context);
                let chat = NewChat {
                    agent: by.agent,
                    model: by.model,
                    ..NewChat::default()
                };
                (Kind::Send, chat, prompt)
            }
            Action::Chat(mut chat) => {
                let prompt = chat.prompt.take().unwrap_or_default();
                (Kind::Chat, chat, prompt)
            }
        };
        let (font, theme) = (self.config.ui.clone(), self.theme.clone());
        let title = cx.new(|cx| {
            let mut input = SearchInput::new(cx);
            input.set_appearance(font.clone(), theme.clone(), cx);
            input.set_placeholder_with(|| fl!("settings-text-shortcuts-title-placeholder"), cx);
            input.set_text_at(&shortcut.title, shortcut.title.len(), cx);
            input
        });
        let model = chat.model.unwrap_or_default();
        let model = cx.new(|cx| {
            let mut input = SearchInput::new(cx);
            input.set_appearance(font.clone(), theme.clone(), cx);
            input.set_text_at(&model, model.len(), cx);
            input
        });
        let text = cx.new(|cx| {
            let mut input = MultilineInput::new(cx);
            input.set_appearance(font, theme, cx);
            input.set_text_at(&body, body.len(), cx);
            input
        });
        let focus = if shortcut.title.is_empty() && body.is_empty() {
            title.read(cx).focus.clone()
        } else {
            text.read(cx).focus.clone()
        };
        // Typing redraws the page, which enables Save once it can be saved.
        let typing = [
            cx.observe(&text, |_, _, cx| cx.notify()),
            cx.observe(&model, |_, _, cx| cx.notify()),
        ];
        self.text_shortcuts.editing = Some(Editing {
            id: shortcut.id,
            kind,
            once,
            agent: chat.agent,
            model,
            muted: chat.muted,
            title,
            text,
            _typing: typing,
        });
        self.set_shortcut_kind(kind, cx);
        window.focus(&focus, cx);
    }

    /// Makes the shortcut being written do `kind`, keeping what was typed.
    fn set_shortcut_kind(&mut self, kind: Kind, cx: &mut Context<Self>) {
        let Some(editing) = &mut self.text_shortcuts.editing else {
            return;
        };
        editing.kind = kind;
        editing.model.update(cx, |input, cx| {
            input.set_placeholder_with(
                move || match kind {
                    Kind::Send => fl!("settings-text-shortcuts-once-model-placeholder"),
                    Kind::Chat | Kind::Run => fl!("settings-text-shortcuts-model-placeholder"),
                },
                cx,
            );
        });
        editing.text.update(cx, |input, cx| {
            input.set_placeholder_with(
                move || match kind {
                    Kind::Send => fl!("settings-text-shortcuts-text-placeholder"),
                    Kind::Chat => fl!("settings-text-shortcuts-prompt-placeholder"),
                    Kind::Run => fl!("settings-text-shortcuts-command-placeholder"),
                },
                cx,
            );
        });
        cx.notify();
    }

    // Keep an existing shortcut's choice visible even when Labs hides it
    // from new shortcuts. The picker and the saved index must agree.
    fn shortcut_agents(
        features: &crate::config::Features,
        current: Option<Agent>,
    ) -> impl Iterator<Item = Agent> {
        Agent::ALL
            .iter()
            .copied()
            .filter(move |&agent| current == Some(agent) || features.chat_agent_enabled(agent))
    }

    /// The first entry of the agent list follows the chat.
    pub(in crate::settings_window) fn pick_shortcut_agent(
        &mut self,
        index: usize,
        cx: &mut Context<Self>,
    ) {
        if let Some(editing) = &mut self.text_shortcuts.editing {
            editing.agent = index.checked_sub(1).and_then(|index| {
                Self::shortcut_agents(&self.config.features, editing.agent).nth(index)
            });
        }
        cx.notify();
    }

    fn save_text_shortcut(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editing) = &self.text_shortcuts.editing else {
            return;
        };
        let Ok(text) = editing.written(cx) else {
            return;
        };
        let shortcut = TextShortcut {
            id: editing.id.clone(),
            title: editing.title.read(cx).text().to_owned(),
            text,
            uses: 0,
            pinned: false,
        };
        // Text past the limit would be cut by every computer: refused here,
        // so a long prompt is never shortened unseen.
        if shortcut.text.chars().count() > MAX_TEXT_CHARS {
            return;
        }
        // Another device may have filled the list while this was written:
        // the draft stays, rather than being saved past the limit and lost.
        let list = Store::current(cx);
        if no_room_for(&list.shortcuts, &shortcut.id) {
            cx.notify();
            return;
        }
        self.text_shortcuts.editing = None;
        // Written or read here whole, so it need not be asked about.
        if Action::of(&shortcut.text) != Action::Send {
            Approved::approve(cx, &shortcut.id, &shortcut.text);
        }
        Store::set(cx, text_shortcuts::with_saved(&list.shortcuts, shortcut));
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn cancel_text_shortcut(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.text_shortcuts.editing = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// The agent of the chat the shortcut starts, or of the one prompt it
    /// sends: the chat's own, or one.
    pub(super) fn shortcut_agent_menu(
        &self,
        agent: Option<Agent>,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        const FIELD: DropdownField = DropdownField::ShortcutAgent;
        let agents = || Self::shortcut_agents(&self.config.features, agent);
        let options: Vec<SharedString> =
            std::iter::once(fl!("settings-text-shortcuts-agent-same").into())
                .chain(agents().map(|agent| agent.display_name().into()))
                .collect();
        let selected = agent
            .and_then(|agent| agents().position(|own| own == agent))
            .map_or(0, |index| index + 1);
        let label = options.get(selected).cloned().unwrap_or_default();
        let view = cx.entity().downgrade();
        let (opener, picker, dismisser) = (view.clone(), view.clone(), view);
        ui::dropdown(
            &self.theme,
            FIELD.selector(),
            label,
            false,
            true,
            self.dropdown.as_ref().filter(|open| open.field == FIELD),
            move |window, cx| {
                let options = options.clone();
                let _ = opener.update(cx, |this, cx| {
                    this.open_dropdown(FIELD, options, selected, window, cx)
                });
            },
            move |index, window, cx| {
                let _ = picker.update(cx, |this, cx| {
                    this.pick_dropdown(FIELD, index, cx);
                    window.focus(&this.focus, cx);
                });
            },
            move |window, cx| {
                let _ = dismisser.update(cx, |this, cx| this.close_dropdown(window, cx));
            },
        )
    }

    /// The shortcut being written, with Save and Cancel.
    pub(super) fn text_shortcut_form(&self, editing: &Editing, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let written = editing.written(cx);
        // The limit counts the whole command, as it is what is kept.
        let length = match &written {
            Ok(text) => text.chars().count(),
            Err(_) => editing.text.read(cx).text().chars().count(),
        };
        let too_long = length > MAX_TEXT_CHARS;
        let no_room = no_room_for(&Store::current(cx).shortcuts, &editing.id);
        let ready = written.is_ok() && !too_long && !no_room;
        let field = |selector: &'static str| {
            div()
                .debug_selector(move || selector.into())
                .px(px(8.))
                .py(px(6.))
                .rounded(px(corners::CONTROL))
                .border_1()
                .border_color(rgb(theme.active))
                .bg(rgb(theme.background))
        };
        let label = |text: String| {
            div()
                .text_size(px(11.))
                .text_color(rgb(theme.subtext()))
                .child(text)
        };
        let warning = |selector: &'static str, text: String| {
            div()
                .debug_selector(move || selector.into())
                .text_size(px(11.))
                .text_color(rgb(theme.ink(theme.palette[1])))
                .child(text)
        };
        let view = cx.entity().downgrade();
        let kinds = ui::segmented(
            theme,
            "text-shortcut-kind",
            &[
                (Kind::Send, fl!("settings-text-shortcuts-picked-send")),
                (Kind::Chat, fl!("settings-text-shortcuts-picked-chat")),
                (Kind::Run, fl!("settings-text-shortcuts-picked-command")),
            ],
            Some(editing.kind),
            true,
            move |kind, _, cx| {
                let _ = view.update(cx, |this, cx| this.set_shortcut_kind(kind, cx));
            },
        );
        let (body, note) = match editing.kind {
            Kind::Send => (fl!("settings-text-shortcuts-text"), None),
            Kind::Chat => (
                fl!("settings-text-shortcuts-prompt"),
                Some(fl!("settings-text-shortcuts-chat-note")),
            ),
            Kind::Run => (
                fl!("settings-text-shortcuts-command"),
                Some(fl!("settings-text-shortcuts-command-note")),
            ),
        };
        let text = editing.text.clone();
        div()
            .debug_selector(|| "text-shortcut-form".into())
            .flex()
            .flex_col()
            .gap(px(6.))
            .my(px(8.))
            .p(px(12.))
            .rounded(px(corners::CONTROL))
            .border_1()
            .border_color(rgb(theme.active))
            .bg(rgb(theme.surface))
            .child(label(fl!("settings-text-shortcuts-title")))
            .child(field("text-shortcut-title").child(editing.title.clone()))
            .child(label(fl!("settings-text-shortcuts-picked")))
            .child(div().flex().child(kinds))
            .children(note.map(label))
            .when(editing.kind == Kind::Send, |form| {
                form.child(self.shortcut_answered_by(editing, cx))
            })
            .when(editing.kind == Kind::Chat, |form| {
                form.child(label(fl!("settings-text-shortcuts-agent")))
                    .child(
                        div()
                            .flex()
                            .child(self.shortcut_agent_menu(editing.agent, cx)),
                    )
                    .child(label(fl!("settings-text-shortcuts-model")))
                    .child(field("text-shortcut-model").child(editing.model.clone()))
                    .child(label(fl!("settings-text-shortcuts-model-note")))
            })
            .child(label(body))
            .child(
                field("text-shortcut-text")
                    // The field takes several lines: Enter starts a new one.
                    .on_key_down(move |event: &KeyDownEvent, window, cx| {
                        let modifiers = event.keystroke.modifiers;
                        if event.keystroke.key != "enter"
                            || modifiers.control
                            || modifiers.alt
                            || modifiers.platform
                            || text.read(cx).is_composing()
                        {
                            return;
                        }
                        text.update(cx, |input, cx| {
                            input.replace_text_in_range(None, "\n", window, cx);
                        });
                        cx.stop_propagation();
                    })
                    .child(editing.text.clone()),
            )
            .children(match written {
                Err(Invalid::Command) => Some(warning(
                    "text-shortcut-invalid",
                    fl!("settings-text-shortcuts-command-invalid"),
                )),
                Err(Invalid::Prompt) => Some(warning(
                    "text-shortcut-invalid",
                    fl!("settings-text-shortcuts-prompt-invalid"),
                )),
                Err(Invalid::Nobody) => Some(warning(
                    "text-shortcut-invalid",
                    fl!("settings-text-shortcuts-once-nobody"),
                )),
                Err(Invalid::Once) => Some(warning(
                    "text-shortcut-invalid",
                    fl!("settings-text-shortcuts-once-invalid"),
                )),
                Err(Invalid::Runs) => Some(warning(
                    "text-shortcut-invalid",
                    fl!("settings-text-shortcuts-send-runs"),
                )),
                Ok(_) | Err(Invalid::Blank) => None,
            })
            .when(no_room, |form| {
                form.child(warning(
                    "text-shortcut-full",
                    fl!("settings-text-shortcuts-full", count = MAX_SHORTCUTS),
                ))
            })
            // Shown near the limit, and why Save is off past it.
            .when(length > MAX_TEXT_CHARS / 10 * 9, |form| {
                form.child(
                    div()
                        .debug_selector(|| "text-shortcut-length".into())
                        .text_size(px(11.))
                        .text_color(rgb(if too_long {
                            theme.ink(theme.palette[1])
                        } else {
                            theme.subtext()
                        }))
                        .child(fl!(
                            "settings-text-shortcuts-length",
                            count = length,
                            limit = MAX_TEXT_CHARS
                        )),
                )
            })
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .child(
                        ui::button(
                            theme,
                            "text-shortcut-cancel",
                            fl!("settings-text-shortcuts-cancel"),
                            true,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.cancel_text_shortcut(window, cx);
                        })),
                    )
                    .child(
                        ui::button(
                            theme,
                            "text-shortcut-save",
                            fl!("settings-text-shortcuts-save"),
                            ready,
                        )
                        .when(ready, |button| {
                            button.on_click(cx.listener(|this, _, window, cx| {
                                this.save_text_shortcut(window, cx);
                            }))
                        }),
                    ),
            )
    }
}
