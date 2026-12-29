//! The composer's role button: what the agent acts as, filled with the
//! role's color, and the menu that switches it. The program tells the agent
//! with the next prompt, so a pick may come while a turn runs.

use super::super::super::chats::{ChatPane, Menu};
use crate::{
    SheprdWindow,
    i18n::fl,
    notifications::safe_text,
    roles::{Badge, Store, defaults},
};
use gpui::{prelude::*, *};
use sheprd_chat_protocol::{Command, RoleBrief};

/// The badges in the menu.
const BADGE: f32 = 20.;
/// The instructions the menu shows of the role in use, in characters: all
/// of any built-in role's. Settings has the rest.
const SHOWN: usize = 4000;

impl SheprdWindow {
    /// The button that opens the role menu, in a chat whose program takes
    /// roles while they are turned on: a quiet mark until the person picks
    /// one.
    pub(super) fn render_chat_role_button(
        &self,
        chat: &ChatPane,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let transcript = chat.session.transcript();
        if transcript.read_only {
            return None;
        }
        let role = transcript.roles.as_ref()?.current();
        // Turned off, a chat still in a role keeps the way out of it.
        if role.is_none() && !self.config.features.agent_roles {
            return None;
        }
        let pane = chat.target.pane_id.clone();
        let id: SharedString = "chat-role-picker".into();
        let chevron = |ink: u32| {
            svg()
                .path("icons/chevron-down.svg")
                .flex_none()
                .size(px(10.))
                .text_color(rgb(ink))
        };
        let setting = fl!("role-setting");
        let button = match role {
            Some(role) => {
                let badge = Badge::from(role);
                let name = safe_text(&role.name, 80);
                self.chat_filled_button(id, badge.fill(), badge.ink())
                    .tooltip(self.chat_setting_hint(&setting, &name))
                    .aria_label(format!("{setting}: {name}"))
                    .child(badge.glyph(13.))
                    .child(
                        div()
                            .max_w(px(160.))
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .child(name),
                    )
                    .child(chevron(badge.ink()))
            }
            None => self
                .chat_header_button(id)
                .tooltip(self.chat_setting_hint(&setting, &fl!("role-none")))
                .aria_label(format!("{setting}: {}", fl!("role-none")))
                .child(self.chat_setting_icon("chat-role", "icons/user.svg"))
                .child(chevron(self.theme.subtext())),
        };
        Some(
            button.on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                cx.stop_propagation();
                Store::reload(cx);
                this.toggle_chat_menu(&pane, Menu::Role, window, cx);
            })),
        )
    }

    /// The role menu's rows, shaped by `row`: no role, then each one with
    /// what it changes, a way to edit them, and the instructions of the one
    /// in use.
    pub(super) fn chat_role_rows(
        &self,
        chat: &ChatPane,
        row: impl Fn(usize, bool) -> Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let theme = &self.theme;
        let small = self.chat_small_text();
        let current = chat.role().map(|role| role.id.clone());
        let roles = Store::current(cx);
        let pane_id = chat.target.pane_id.clone();
        let pick = |row: Stateful<Div>, role: Option<RoleBrief>, cx: &mut Context<Self>| {
            let pane = pane_id.clone();
            row.on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                cx.stop_propagation();
                this.toggle_chat_menu(&pane, Menu::Role, window, cx);
                let role = role.clone().map(Box::new);
                this.chat_send(&pane, Command::SetRole { role }, cx);
            }))
            .into_any_element()
        };
        let line = |mark: AnyElement, name: String, detail: Option<String>| {
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(mark)
                .child(div().flex_1().min_w_0().truncate().child(name))
                .children(detail.map(|detail| {
                    div()
                        .flex_none()
                        .text_size(small)
                        .text_color(rgb(theme.subtext()))
                        .child(detail)
                }))
        };
        let empty = div()
            .flex_none()
            .size(px(BADGE))
            .rounded(px(BADGE * 0.28))
            .border_1()
            .border_dashed()
            .border_color(rgb(theme.muted));
        let none = row(0, current.is_none()).child(line(
            empty.into_any_element(),
            fl!("role-none"),
            Some(fl!("role-none-detail")),
        ));
        let mut rows = vec![pick(none, None, cx)];
        let on = self.config.features.agent_roles;
        for (index, kept) in roles.roles.iter().enumerate() {
            let role = &kept.brief.role;
            let chosen = current.as_deref() == Some(role.id.as_str());
            if !on && !chosen {
                continue;
            }
            let shown = row(index + 1, chosen).child(line(
                Badge::from(role).element(BADGE).into_any_element(),
                safe_text(&role.name, 80),
                defaults(&kept.brief),
            ));
            rows.push(pick(shown, Some(kept.brief.clone()), cx));
        }
        let pane = pane_id.clone();
        rows.push(
            row(roles.roles.len() + 1, false)
                .debug_selector(|| "chat-role-edit".into())
                .mt(px(4.))
                .text_color(rgb(theme.subtext()))
                .child(fl!("role-edit"))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    this.toggle_chat_menu(&pane, Menu::Role, window, cx);
                    crate::settings_window::open_roles(cx.weak_entity(), cx);
                }))
                .into_any_element(),
        );
        // Under every role, so that long instructions push none out of sight.
        let used = roles
            .roles
            .iter()
            .find(|kept| current.as_deref() == Some(kept.brief.role.id.as_str()));
        rows.extend(used.map(|kept| {
            div()
                .debug_selector(|| "chat-role-instructions".into())
                .mt(px(4.))
                .px(px(8.))
                .py(px(6.))
                .border_t_1()
                .border_color(rgb(theme.active))
                .flex()
                .flex_col()
                .text_size(small)
                .text_color(rgb(theme.subtext()))
                .children(
                    kept.brief
                        .instructions
                        .lines()
                        .take(200)
                        .scan(SHOWN, |left, line| {
                            let shown = safe_text(line, *left);
                            *left = left.checked_sub(line.chars().count())?;
                            Some(div().min_h(px(8.)).child(shown))
                        }),
                )
                .into_any_element()
        }));
        rows
    }

    /// The person changed `brief` in Settings: the chats of this window that
    /// act in it are told the new version with their next prompt.
    pub(crate) fn chat_role_edited(&mut self, brief: &RoleBrief, cx: &mut Context<Self>) {
        let panes: Vec<String> = self
            .chats
            .panes()
            .filter(|chat| chat.attached())
            .filter(|chat| chat.role().is_some_and(|role| role.id == brief.role.id))
            .map(|chat| chat.target.pane_id.clone())
            .collect();
        for pane in panes {
            let role = Some(Box::new(brief.clone()));
            self.chat_send(&pane, Command::SetRole { role }, cx);
        }
    }
}
