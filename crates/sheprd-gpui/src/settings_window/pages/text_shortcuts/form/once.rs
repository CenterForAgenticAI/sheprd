//! Who answers what a shortcut sends to the chat: its agent, or another one
//! for that prompt alone, and how much of the conversation that one sees.
// i18n: migrated
use super::{Editing, SettingsWindow};
use crate::{config::corners, i18n::fl, settings_window::ui};
use gpui::{prelude::*, *};
use sheprd_chat_protocol::OnceContext;

impl SettingsWindow {
    /// Has another agent answer the shortcut's prompt, seeing this much, or
    /// the chat's own. What was picked for the other stays while it shows.
    fn set_shortcut_once(&mut self, once: Option<OnceContext>, cx: &mut Context<Self>) {
        if let Some(editing) = &mut self.text_shortcuts.editing {
            editing.once = once;
        }
        cx.notify();
    }

    pub(super) fn shortcut_answered_by(&self, editing: &Editing, cx: &Context<Self>) -> Div {
        let theme = &self.theme;
        let quiet = |text: String| {
            div()
                .text_size(px(11.))
                .text_color(rgb(theme.subtext()))
                .child(text)
        };
        let view = cx.entity().downgrade();
        let who = ui::segmented(
            theme,
            "text-shortcut-answered",
            &[
                (false, fl!("settings-text-shortcuts-answered-chat")),
                (true, fl!("settings-text-shortcuts-answered-once")),
            ],
            Some(editing.once.is_some()),
            true,
            move |another, _, cx| {
                let _ = view.update(cx, |this, cx| {
                    this.set_shortcut_once(another.then(OnceContext::default), cx);
                });
            },
        );
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(quiet(fl!("settings-text-shortcuts-answered")))
            .child(div().flex().child(who))
            .children(
                editing
                    .once
                    .map(|context| self.shortcut_once(editing, context, cx)),
            )
    }

    /// Which other agent it is, and what it sees.
    fn shortcut_once(&self, editing: &Editing, context: OnceContext, cx: &Context<Self>) -> Div {
        let theme = &self.theme;
        let quiet = |text: String| {
            div()
                .text_size(px(11.))
                .text_color(rgb(theme.subtext()))
                .child(text)
        };
        let view = cx.entity().downgrade();
        let contexts = ui::segmented(
            theme,
            "text-shortcut-context",
            &[
                (
                    OnceContext::Prompt,
                    fl!("settings-text-shortcuts-once-prompt"),
                ),
                (
                    OnceContext::Short,
                    fl!("settings-text-shortcuts-once-short"),
                ),
                (OnceContext::Full, fl!("settings-text-shortcuts-once-full")),
            ],
            Some(context),
            true,
            move |context, _, cx| {
                let _ = view.update(cx, |this, cx| this.set_shortcut_once(Some(context), cx));
            },
        );
        let (note, color) = match context {
            OnceContext::Prompt => (
                fl!("settings-text-shortcuts-once-prompt-note"),
                theme.subtext(),
            ),
            OnceContext::Short => (
                fl!("settings-text-shortcuts-once-short-note"),
                theme.subtext(),
            ),
            OnceContext::Full => (
                fl!("settings-text-shortcuts-once-full-note"),
                theme.ink(theme.palette[3]),
            ),
        };
        div()
            .debug_selector(|| "text-shortcut-once".into())
            .flex()
            .flex_col()
            .gap(px(6.))
            .pl(px(10.))
            .border_l_2()
            .border_color(rgb(theme.active))
            .child(quiet(fl!("settings-text-shortcuts-once-agent")))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(self.shortcut_agent_menu(editing.agent, cx))
                    .child(
                        div()
                            .debug_selector(|| "text-shortcut-model".into())
                            .flex_1()
                            .min_w_0()
                            .px(px(8.))
                            .py(px(6.))
                            .rounded(px(corners::CONTROL))
                            .border_1()
                            .border_color(rgb(theme.active))
                            .bg(rgb(theme.background))
                            .child(editing.model.clone()),
                    ),
            )
            .child(quiet(fl!("settings-text-shortcuts-once-context")))
            .child(div().flex().child(contexts))
            .child(div().text_size(px(11.)).text_color(rgb(color)).child(note))
    }
}
