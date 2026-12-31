//! A single composer chat can share the window's controls. Split panes,
//! observed terminals and chats without a tab strip keep their own headers.
use super::{
    ChatInput, ChatPane, SheprdWindow, Status, StyledFont, activity, corners, fl, pane_bounds,
};
use crate::{browser::Shown, config::HeaderLayout, herdr_settings::TabBarPosition};
use gpui::{prelude::*, *};

impl SheprdWindow {
    // Resolve the displayed pane, not keyboard focus: opening a menu or moving
    // focus to the sidebar must not reflow the transcript or change the target.
    pub(crate) fn header_chat(&self, cx: &App) -> Option<(&ChatPane, Bounds<Pixels>)> {
        if self.chats.panes().next().is_none()
            || self.is_split()
            || self.activity_section().is_some()
            || self.tab_bar_position() != TabBarPosition::Top
        {
            return None;
        }
        let group = self.group_slots().first()?.id;
        if self.strip_hidden(group, cx) {
            return None;
        }
        let (id, bounds) = match self.group_shown(group, cx) {
            Shown::Terminal if self.live.surface_ready() => {
                let surface = self.live.surface.as_ref()?;
                let [pane] = surface.panes.as_slice() else {
                    return None;
                };
                if surface.popup.is_some() {
                    return None;
                }
                (
                    pane.pane_id.clone(),
                    pane_bounds(
                        pane.inner_rect,
                        self.cell_width,
                        self.config.terminal.line_height(),
                    ),
                )
            }
            Shown::Page(tab) => {
                let panes = self.core_terminals.visible_chat_panes(tab);
                let [terminal] = panes.as_slice() else {
                    return None;
                };
                (
                    self.core_chat_key(tab, terminal),
                    self.core_pane_view(tab)?.read(cx).bounds()?,
                )
            }
            _ => return None,
        };
        let chat = self.chats.pane(&id)?;
        if !self.chats.shown(&id)
            || !chat.attached()
            || chat.input() != ChatInput::Composer
            || matches!(
                chat.session.transcript().status,
                Status::Failed { .. } | Status::Exited { .. }
            )
        {
            return None;
        }
        Some((chat, bounds))
    }

    pub(super) fn chat_header_collapsed(&self, chat: &ChatPane, cx: &App) -> bool {
        !chat.rail_state.header_open && self.chat_header_shared(chat, cx)
    }

    /// Whether `chat` shares the window's controls, its header open or not.
    pub(super) fn chat_header_shared(&self, chat: &ChatPane, cx: &App) -> bool {
        self.header_chat(cx)
            .is_some_and(|(shown, _)| shown.target == chat.target)
    }

    pub(crate) fn chat_displays_pull_request(&self, url: &str, cx: &App) -> bool {
        self.header_chat(cx).is_some_and(|(chat, bounds)| {
            self.chat_rail_shows(chat, bounds) && self.rail_displays_pull_request(chat, url)
        })
    }

    pub(crate) fn render_titlebar_chat(&self, cx: &mut Context<Self>) -> Option<Div> {
        let (chat, _) = self.header_chat(cx)?;
        let pane = chat.target.pane_id.clone();
        let menu_pane = pane.clone();
        let open = chat.rail_state.header_open;
        let transcript = chat.session.transcript();
        let state = activity::State::of(transcript, self.chat_needs_input(chat));
        let label = fl!("chat-header-actions");
        let hint = format!("{label} · {}", state.text(transcript));
        let theme = &self.theme;
        let toggle = div()
            .id("chat-header-actions")
            .debug_selector(|| "chat-header-actions".into())
            .role(Role::Button)
            .aria_label(hint.clone())
            .map(|button| self.chrome_stop(crate::window::chrome_focus::Region::TitleBar, button))
            .tooltip(self.chat_hint(hint))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(4.))
            .px(px(6.))
            .h(px(22.))
            .rounded(px(corners::CONTROL))
            .cursor_pointer()
            .when(open, |button| button.bg(rgb(theme.active)))
            .hover(|button| button.bg(rgb(theme.active)))
            .child(state.mark(theme))
            .child(
                svg()
                    .path(if open {
                        "icons/chevron-up.svg"
                    } else {
                        "icons/chevron-down.svg"
                    })
                    .size(px(12.))
                    .text_color(rgb(theme.foreground)),
            )
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.open_chat_pane_menu(&menu_pane, event.position, window, cx);
                }),
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                cx.stop_propagation();
                if let Some(chat) = this.chats.pane_mut(&pane) {
                    chat.rail_state.header_open = !chat.rail_state.header_open;
                    cx.notify();
                }
            }));
        Some(
            div()
                .debug_selector(|| "titlebar-chat".into())
                .flex_none()
                .flex()
                .items_center()
                .gap(px(3.))
                .pr(px(4.))
                .text_font(&self.config.ui)
                .text_size(px(self.config.ui.size))
                .text_color(rgb(theme.subtext()))
                .when(!open, |row| {
                    // No count of `transcript.clients`: those are connections, the
                    // remote control daemon's among them, not people. Guests
                    // watching a share are counted on its button.
                    row.children(self.render_chat_machine_control(chat, cx))
                        .children(self.render_chat_display_control(chat, cx))
                        .children(self.chat_link_button(chat, cx))
                        .children(self.chat_share_button(
                            chat,
                            self.config.header_layout == HeaderLayout::OneRow,
                            cx,
                        ))
                })
                .child(toggle),
        )
    }

    pub(super) fn chat_link_button(
        &self,
        chat: &ChatPane,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        if !chat.attached() || chat.target.existing.is_some() {
            return None;
        }
        let target = chat.target.clone();
        let label = fl!("chat-copy-link");
        Some(
            div()
                .id("chat-copy-link")
                .debug_selector(|| "chat-copy-link".into())
                .role(Role::Button)
                .aria_label(label.clone())
                .tooltip(self.chat_hint(label))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .size(px(22.))
                .rounded(px(corners::CONTROL))
                .cursor_pointer()
                .hover(|button| button.bg(rgb(self.theme.active)))
                .child(
                    svg()
                        .path("icons/link.svg")
                        .size(px(13.))
                        .text_color(rgb(self.theme.subtext())),
                )
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    use crate::window::{Flash, clipboard::write::write_item};
                    cx.stop_propagation();
                    let Some((_, text)) = this
                        .chats
                        .at(&target)
                        .and_then(|chat| this.chat_reference(chat, cx))
                    else {
                        this.show_flash(Flash::warning(fl!("finder-link-gone")), cx);
                        return;
                    };
                    write_item(ClipboardItem::new_string(text), cx);
                    this.show_flash(Flash::success(fl!("chat-copy-link-done")), cx);
                })),
        )
    }

    pub(super) fn chat_share_button(
        &self,
        chat: &ChatPane,
        compact: bool,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        if !chat.attached() {
            return None;
        }
        let target = chat.target.clone();
        let share_key = crate::remote::share_pane_key(&target);
        let agent = chat.session.agent().to_owned();
        let sharing = crate::remote::Supervisor::is_pane_shared(&share_key, cx);
        let viewers = crate::remote::Supervisor::pane_viewers(&share_key, cx).unwrap_or(0);
        let theme = &self.theme;
        let ink = if sharing {
            crate::menu::accent(theme)
        } else {
            rgb(theme.subtext())
        };
        let wash = |share| rgb(crate::config::mix(theme.surface, theme.palette[4], share));
        let label = match (sharing, viewers) {
            (true, 0) => fl!("chat-sharing"),
            (true, count) => fl!("chat-sharing-watching", count = count),
            (false, _) => fl!("chat-share"),
        };
        Some(
            div()
                .id("chat-share")
                .debug_selector(|| "chat-share".into())
                .role(Role::Button)
                .aria_label(label.clone())
                .tooltip(self.chat_hint(label.clone()))
                .flex_none()
                .flex()
                .items_center()
                .gap(px(4.))
                .px(px(6.))
                .h(px(22.))
                .rounded(px(corners::CONTROL))
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .text_color(ink)
                .map(|button| match sharing {
                    true => button
                        .debug_selector(|| "chat-share-live".into())
                        .px(px(9.))
                        .rounded_full()
                        .bg(wash(16))
                        .hover(|button| button.bg(wash(26)))
                        .child(
                            div()
                                .flex_none()
                                .size(px(6.))
                                .rounded_full()
                                .bg(crate::menu::accent(theme)),
                        ),
                    false => button
                        .hover(|button| button.bg(rgb(theme.active)))
                        .child(svg().path("icons/share.svg").size(px(13.)).text_color(ink)),
                })
                .when(!compact || sharing, |button| button.child(label))
                .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    if sharing {
                        let anchor = event.position() + point(px(0.), px(18.));
                        this.open_live_share(&target, agent.clone(), anchor, window, cx);
                    } else {
                        this.open_share_session_for(&target, agent.clone(), window, cx);
                    }
                })),
        )
    }
}
