//! The sign-in card over the composer when the chat's agent needs signing
//! in: one button per way to sign in, then the code and page the agent's
//! login gives, until the program reconnects signed in. The page opens and
//! the code is copied on their own (`window::sign_in`), so one click signs in.

use super::super::chats::{ChatPane, Menu};
use super::Hues;
use crate::config::mix;
use crate::i18n::fl;
use crate::{SheprdWindow, config::corners, fonts::StyledFont, notifications::safe_text};
use gpui::{prelude::*, *};
use sheprd_chat_protocol::{AuthMethodKind, AuthOption, AuthState};

/// Characters of the agent's message or instructions shown.
const MESSAGE: usize = 400;

impl SheprdWindow {
    /// The card while the transcript asks to sign in, else nothing.
    pub(super) fn render_chat_sign_in(
        &self,
        chat: &ChatPane,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        if let Some(warning) = chat.model_warning() {
            return Some(
                div()
                    .debug_selector(|| "chat-model-status".into())
                    .when(matches!(chat.menu, Some(Menu::Setting(_))), |row| {
                        row.invisible()
                    })
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .mx(px(12.))
                    .mb(px(6.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(self.sign_in_note(&warning.message(), self.theme.foreground)),
                    )
                    .when(!chat.updating_models() && chat.menu.is_none(), |row| {
                        row.children(self.model_menu_actions(chat, cx))
                    }),
            );
        }
        if chat.needs_models() {
            return Some(
                div()
                    .debug_selector(|| "chat-setup-models".into())
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .mx(px(12.))
                    .mb(px(6.))
                    .child(self.sign_in_note(&fl!("settings-models-setup"), self.theme.foreground))
                    .children(self.model_menu_actions(chat, cx)),
            );
        }
        let auth = chat.session.transcript().auth.as_ref()?;
        let theme = &self.theme;
        let hues = Hues::of(theme);
        let pane_id = chat.target.pane_id.clone();
        let agent = safe_text(&auth.agent_name, 40);
        let (title, border, body): (String, u32, Vec<AnyElement>) = match &auth.state {
            AuthState::Required { message } => (
                fl!("chat-sign-in-title", agent = agent.clone()),
                hues.yellow,
                vec![
                    self.sign_in_note(message, theme.muted),
                    self.sign_in_methods(&pane_id, &auth.methods, cx),
                ],
            ),
            AuthState::Failed { message } => (
                fl!("chat-sign-in-failed", agent = agent.clone()),
                hues.red,
                vec![
                    self.sign_in_note(message, hues.red),
                    self.sign_in_methods(&pane_id, &auth.methods, cx),
                ],
            ),
            AuthState::InProgress {
                url,
                user_code,
                instructions,
                expects_code,
                code_label,
                ..
            } => {
                let mut body = vec![self.sign_in_note(instructions, theme.muted)];
                let code = user_code
                    .as_deref()
                    .and_then(super::super::window::sign_in::device_code);
                if let Some(code) = code {
                    body.push(self.sign_in_code(code, cx));
                }
                if *expects_code {
                    let label = code_label
                        .clone()
                        .unwrap_or_else(|| fl!("chat-sign-in-code"));
                    body.push(self.sign_in_note(
                        &fl!("chat-sign-in-paste", label = safe_text(&label, 40)),
                        theme.foreground,
                    ));
                }
                let mut actions: Vec<AnyElement> = Vec::new();
                // A page off the agent's own sign-in sites, which a program on
                // another computer could name, is shown but never opened.
                let trusted = url
                    .clone()
                    .filter(|url| super::super::window::sign_in::trusted(&auth.agent, url));
                if let Some(url) = url.as_ref().filter(|_| trusted.is_none()) {
                    body.push(self.sign_in_note(
                        &fl!("chat-sign-in-untrusted", url = safe_text(url, 200)),
                        hues.red,
                    ));
                }
                if let Some(url) = trusted {
                    let label = fl!("chat-sign-in-open");
                    actions.push(
                        self.sign_in_button("chat-sign-in-open", label, true)
                            .on_click(move |_, _, cx| {
                                cx.stop_propagation();
                                cx.open_url(&url);
                            })
                            .into_any_element(),
                    );
                }
                let cancel_pane = pane_id.clone();
                actions.push(
                    self.sign_in_button("chat-sign-in-cancel", fl!("chat-sign-in-cancel"), false)
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            this.chat_cancel_sign_in(&cancel_pane, cx);
                        }))
                        .into_any_element(),
                );
                body.push(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(6.))
                        .children(actions)
                        .into_any_element(),
                );
                (
                    fl!("chat-sign-in-progress", agent = agent.clone()),
                    theme.primary(),
                    body,
                )
            }
        };
        Some(
            div()
                .debug_selector(|| "chat-sign-in".into())
                .flex_none()
                .flex()
                .flex_col()
                .gap(px(6.))
                .mx(px(12.))
                .mb(px(6.))
                .p(px(10.))
                .rounded(px(corners::CONTROL))
                .border_1()
                .border_color(rgb(border))
                .bg(rgb(theme.surface))
                .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                .children(body),
        )
    }

    pub(super) fn model_menu_actions(
        &self,
        chat: &ChatPane,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        if !chat.attached()
            || !chat.session.catch_up.current()
            || chat.updating_models()
            || chat.session.transcript().read_only
        {
            return None;
        }
        let target = chat.target.clone();
        let cursor = chat.session.since();
        let can_reload = chat
            .session
            .transcript()
            .options
            .iter()
            .any(crate::chat::models::refresh_option);
        can_reload.then(|| {
            div().child(
                self.sign_in_button("chat-models-refresh", fl!("settings-models-reload"), false)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        if let Some(chat) = this.chats.pane_mut(&target.pane_id)
                            && chat.is_current(&target, cursor)
                        {
                            chat.request_models(None, std::time::Instant::now());
                            cx.notify();
                        }
                    })),
            )
        })
    }

    fn sign_in_note(&self, text: &str, color: u32) -> AnyElement {
        div()
            .text_size(self.chat_small_text())
            .text_color(rgb(color))
            .child(safe_text(text, MESSAGE))
            .into_any_element()
    }

    /// One button per sign-in method; the first that signs in through a
    /// browser is the main one.
    fn sign_in_methods(
        &self,
        pane_id: &str,
        methods: &[AuthOption],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let primary = methods
            .iter()
            .position(|method| method.kind != AuthMethodKind::ApiKey)
            .unwrap_or(0);
        div()
            .flex()
            .flex_wrap()
            .gap(px(6.))
            .children(methods.iter().enumerate().map(|(index, method)| {
                let pane_id = pane_id.to_owned();
                let method_id = method.id.clone();
                let selector = format!("chat-sign-in-method-{index}");
                self.sign_in_button(selector, safe_text(&method.name, 60), index == primary)
                    .when_some(method.description.clone(), |button, description| {
                        let (foreground, surface) = (self.theme.foreground, self.theme.surface);
                        let text = SharedString::from(safe_text(&description, 120));
                        button.tooltip(move |_, cx| {
                            cx.new(|_| crate::menu::SettingsHint {
                                text: text.clone(),
                                foreground,
                                surface,
                            })
                            .into()
                        })
                    })
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        this.chat_start_sign_in(&pane_id, &method_id, cx);
                    }))
            }))
            .into_any_element()
    }

    /// The one-time code to enter on the sign-in page, with a copy button.
    fn sign_in_code(&self, code: &str, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.theme;
        let copied = code.to_owned();
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(
                div()
                    .debug_selector(|| "chat-sign-in-user-code".into())
                    .px(px(10.))
                    .py(px(4.))
                    .rounded(px(corners::CONTROL))
                    .bg(rgb(theme.background))
                    .text_font(&self.config.ui)
                    .text_size(px(18.))
                    .font_weight(FontWeight::BOLD)
                    .child(safe_text(code, 40)),
            )
            .child(
                self.sign_in_button("chat-sign-in-copy", fl!("chat-sign-in-copy"), false)
                    .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()));
                    })),
            )
            .into_any_element()
    }

    fn sign_in_button(
        &self,
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        primary: bool,
    ) -> Stateful<Div> {
        let theme = &self.theme;
        let accent = theme.primary();
        let (fill, hover, ink, border) = if primary {
            (
                accent,
                mix(accent, theme.foreground, 14),
                theme.text_on(accent),
                accent,
            )
        } else {
            (
                mix(theme.background, accent, 12),
                mix(theme.background, accent, 22),
                theme.ink(theme.foreground),
                mix(theme.background, accent, 40),
            )
        };
        let id: SharedString = id.into();
        let selector = id.to_string();
        div()
            .id(id)
            .debug_selector(move || selector.clone())
            .role(Role::Button)
            .flex_none()
            .px(px(12.))
            .py(px(4.))
            .rounded_full()
            .border_1()
            .border_color(rgb(border))
            .bg(rgb(fill))
            .text_size(self.chat_small_text())
            .text_color(rgb(ink))
            .font_weight(if primary {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::MEDIUM
            })
            .cursor_pointer()
            .hover(move |style| style.bg(rgb(hover)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(label.into())
    }
}

/// Whether the composer's next Enter answers the sign-in rather than the
/// agent: the login asked for a code or key.
pub(in crate::chat) fn wants_code(chat: &ChatPane) -> bool {
    matches!(
        chat.session
            .transcript()
            .auth
            .as_ref()
            .map(|auth| &auth.state),
        Some(AuthState::InProgress {
            expects_code: true,
            ..
        })
    )
}
