//! Redesigned in-app ("Sheprd") notification cards for unified desktop alerts:
//! stacked cards (up to 3 visible + `+N more` overflow pill), kind-coded accent
//! stripe and badge, host + category pills, highlighted PR/CI digest row,
//! readable excerpts, hover-to-pause lifetime, quick-mute for chats, and inline
//! interactive action buttons (Allow/Deny, question choices, Open PR, `::next`).
// i18n: migrated

use super::badge;
use crate::{
    SheprdWindow,
    config::{corners, mix},
    fonts::StyledFont,
    i18n::fl,
    notifications::{
        desktop::{DesktopAlert, DesktopAlertKind, DesktopAlertTarget, DesktopAlerts},
        safe_text,
    },
};
use gpui::{prelude::*, *};
use std::time::Instant;

/// Maximum label length for an inline `::next` quick-send pill.
const NEXT_LABEL_LIMIT: usize = 30;

impl SheprdWindow {
    /// Accent color for one desktop alert kind, respecting theme readability.
    fn desktop_alert_accent(&self, kind: DesktopAlertKind) -> u32 {
        self.theme.ink(match kind {
            DesktopAlertKind::Question | DesktopAlertKind::Automation => self.theme.palette[3],
            DesktopAlertKind::Finished | DesktopAlertKind::PrReady => self.theme.palette[2],
            DesktopAlertKind::Error => self.theme.palette[1],
            DesktopAlertKind::PrWatch => self.theme.primary(),
        })
    }

    /// Renders one redesigned in-app Sheprd notification card.
    pub(super) fn desktop_alert_card(
        &self,
        alert: &DesktopAlert,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = alert.id;
        let accent = self.desktop_alert_accent(alert.kind);
        let border_color = if alert.wizz {
            accent
        } else {
            mix(self.theme.surface, self.theme.foreground, 18)
        };
        let icon_path = alert
            .agent
            .map(|agent| agent.path())
            .unwrap_or_else(|| alert.kind.icon_path());
        let pill_bg = mix(self.theme.surface, accent, 16);
        let digest_bg = mix(self.theme.surface, accent, 10);
        let target_click = alert.target.clone();
        let can_mute = matches!(alert.target, DesktopAlertTarget::Chat { .. });

        let mut header = div().flex().items_center().gap(px(6.)).min_w_0();
        if let Some(host) = alert.host_label.as_deref().filter(|s| !s.is_empty()) {
            header = header.child(
                div()
                    .flex_none()
                    .max_w(px(110.))
                    .truncate()
                    .text_size(px((self.config.ui.size - 1.5).max(10.)))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(self.theme.muted))
                    .child(SharedString::from(host.to_owned())),
            );
        }
        if let Some(pill) = alert.category_pill.as_deref().filter(|s| !s.is_empty()) {
            header = header.child(
                div()
                    .flex_none()
                    .max_w(px(140.))
                    .truncate()
                    .px(px(6.))
                    .py(px(1.))
                    .rounded(px(999.))
                    .bg(rgb(pill_bg))
                    .text_size(px((self.config.ui.size - 2.).max(10.)))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(accent))
                    .child(SharedString::from(pill.to_owned())),
            );
        }

        let mut actions_row: Vec<AnyElement> = Vec::new();
        if let Some(request) = &alert.request {
            for (index, answer) in request.answers.iter().enumerate() {
                let req = request.clone();
                let target_fallback = alert.target.clone();
                let primary = index == 0;
                let bg = if primary {
                    mix(self.theme.surface, accent, 20)
                } else {
                    self.theme.active
                };
                let hover_bg = if primary {
                    mix(self.theme.surface, accent, 32)
                } else {
                    mix(self.theme.active, self.theme.foreground, 12)
                };
                let text_color = if primary {
                    accent
                } else {
                    self.theme.foreground
                };
                actions_row.push(
                    div()
                        .id(SharedString::from(format!(
                            "desktop-alert-answer-{id}-{index}"
                        )))
                        .debug_selector(move || format!("desktop-alert-answer-{id}-{index}"))
                        .cursor_pointer()
                        .px(px(9.))
                        .py(px(4.))
                        .rounded(px(corners::CONTROL))
                        .bg(rgb(bg))
                        .hover(move |s| s.bg(rgb(hover_bg)))
                        .text_size(px((self.config.ui.size - 1.).max(11.)))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(text_color))
                        .child(SharedString::from(answer.label.clone()))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            if !this.answer_from_notification(&req, index, cx) {
                                this.open_desktop_alert_target(&target_fallback, window, cx);
                            }
                            cx.default_global::<DesktopAlerts>().dismiss_id(id);
                            cx.notify();
                        }))
                        .into_any_element(),
                );
            }
        } else {
            if let Some(pr_url) = &alert.pr_url {
                let url = pr_url.clone();
                let bg = mix(self.theme.surface, accent, 18);
                let hover_bg = mix(self.theme.surface, accent, 30);
                actions_row.push(
                    div()
                        .id(SharedString::from(format!("desktop-alert-open-pr-{id}")))
                        .debug_selector(move || format!("desktop-alert-open-pr-{id}"))
                        .cursor_pointer()
                        .px(px(8.))
                        .py(px(4.))
                        .rounded(px(corners::CONTROL))
                        .bg(rgb(bg))
                        .hover(move |s| s.bg(rgb(hover_bg)))
                        .flex()
                        .items_center()
                        .gap(px(5.))
                        .text_size(px((self.config.ui.size - 1.).max(11.)))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(accent))
                        .child(
                            svg()
                                .path("icons/pull-request.svg")
                                .size(px(12.))
                                .text_color(rgb(accent)),
                        )
                        .child(fl!("notifications-action-open-pr"))
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.stop_propagation();
                            cx.open_url(&url);
                            cx.default_global::<DesktopAlerts>().dismiss_id(id);
                            cx.notify();
                        }))
                        .into_any_element(),
                );
            }
            if let Some(next_text) = &alert.next_step {
                let text = next_text.clone();
                let label = safe_text(next_text, NEXT_LABEL_LIMIT);
                let target_send = alert.target.clone();
                let bg = self.theme.active;
                let hover_bg = mix(self.theme.active, self.theme.foreground, 14);
                let fg = self.theme.foreground;
                actions_row.push(
                    div()
                        .id(SharedString::from(format!("desktop-alert-next-{id}")))
                        .debug_selector(move || format!("desktop-alert-next-{id}"))
                        .cursor_pointer()
                        .max_w(px(210.))
                        .px(px(8.))
                        .py(px(4.))
                        .rounded(px(corners::CONTROL))
                        .bg(rgb(bg))
                        .hover(move |s| s.bg(rgb(hover_bg)))
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .text_size(px((self.config.ui.size - 1.).max(11.)))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(fg))
                        .child(
                            svg()
                                .path("icons/arrow-right.svg")
                                .size(px(11.))
                                .text_color(rgb(self.theme.muted)),
                        )
                        .child(div().truncate().child(SharedString::from(label)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.send_next_from_alert(&target_send, &text, cx);
                            cx.default_global::<DesktopAlerts>().dismiss_id(id);
                            cx.notify();
                        }))
                        .into_any_element(),
                );
            }
        }

        let mut controls = div().flex_none().flex().items_center().gap(px(2.));
        if can_mute {
            let target_mute = alert.target.clone();
            let mute_hint = SharedString::from(fl!("notifications-mute-chat"));
            let (foreground, surface) = (self.theme.foreground, self.theme.surface);
            controls = controls.child(
                div()
                    .id(SharedString::from(format!("desktop-alert-mute-{id}")))
                    .debug_selector(move || format!("desktop-alert-mute-{id}"))
                    .size(px(22.))
                    .rounded(px(corners::CONTROL))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(self.theme.active)))
                    .tooltip(move |_, cx| {
                        cx.new(|_| crate::usage::Hint {
                            text: mute_hint.clone(),
                            foreground,
                            surface,
                        })
                        .into()
                    })
                    .child(
                        svg()
                            .path("icons/bell-off.svg")
                            .size(px(12.))
                            .text_color(rgb(self.theme.muted)),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.mute_desktop_alert_target(&target_mute, cx);
                        cx.default_global::<DesktopAlerts>().dismiss_id(id);
                        cx.notify();
                    })),
            );
        }
        controls = controls.child(
            div()
                .id(SharedString::from(format!("desktop-alert-dismiss-{id}")))
                .debug_selector(move || format!("desktop-alert-dismiss-{id}"))
                .size(px(22.))
                .rounded(px(corners::CONTROL))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|s| s.bg(rgb(self.theme.active)))
                .child(
                    svg()
                        .path("icons/close.svg")
                        .size(px(11.))
                        .text_color(rgb(self.theme.muted)),
                )
                .on_click(cx.listener(move |_, _, _, cx| {
                    cx.stop_propagation();
                    cx.default_global::<DesktopAlerts>().dismiss_id(id);
                    cx.notify();
                })),
        );

        let title = SharedString::from(alert.title.clone());
        let mut content = div()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .flex()
            .flex_col()
            .gap(px(4.));
        if alert.host_label.is_some() || alert.category_pill.is_some() {
            content = content.child(header);
        }
        content = content.child(
            div()
                .debug_selector({
                    let title = title.clone();
                    move || format!("desktop-alert-title-{id}: {title}")
                })
                .truncate()
                .font_weight(FontWeight::SEMIBOLD)
                .child(title),
        );
        if let Some(digest) = &alert.digest_line {
            content = content.child(
                div()
                    .debug_selector(move || format!("desktop-alert-digest-{id}"))
                    .px(px(7.))
                    .py(px(3.))
                    .rounded(px(corners::CONTROL))
                    .bg(rgb(digest_bg))
                    .text_size(px((self.config.ui.size - 1.).max(11.)))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(self.theme.foreground))
                    .truncate()
                    .child(SharedString::from(digest.clone())),
            );
        }
        if let Some(body) = &alert.body {
            content = content.child(
                div()
                    .debug_selector(move || format!("desktop-alert-body-{id}"))
                    .max_h(px(62.))
                    .overflow_hidden()
                    .text_size(px((self.config.ui.size - 0.5).max(11.)))
                    .text_color(rgb(self.theme.muted))
                    .child(SharedString::from(body.clone())),
            );
        }
        if !actions_row.is_empty() {
            content = content.child(
                div()
                    .mt(px(3.))
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(6.))
                    .children(actions_row),
            );
        }

        div()
            .id(SharedString::from(format!("desktop-alert-{id}")))
            .debug_selector(move || format!("desktop-alert-{id}"))
            .occlude()
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .on_hover(cx.listener(move |_, hovered, _, cx| {
                let target = if *hovered { Some(id) } else { None };
                cx.default_global::<DesktopAlerts>()
                    .set_hovered(target, Instant::now());
            }))
            .on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.open_desktop_alert_target(&target_click, window, cx);
                cx.default_global::<DesktopAlerts>().dismiss_id(id);
                cx.notify();
            }))
            .w_full()
            .flex_none()
            .overflow_hidden()
            .rounded(px(corners::PANEL))
            .border_1()
            .border_color(rgb(border_color))
            .bg(rgb(self.theme.surface))
            .text_color(rgb(self.theme.foreground))
            .text_font(&self.config.ui)
            .text_size(px(self.config.ui.size))
            .flex()
            .items_stretch()
            .child(
                // Kind-coded left accent stripe.
                div().flex_none().w(px(3.)).bg(rgb(accent)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .p(px(10.))
                    .flex()
                    .items_start()
                    .gap(px(10.))
                    .child(badge::circle(
                        badge::Mark::Icon(icon_path),
                        &self.theme,
                        accent,
                    ))
                    .child(content)
                    .child(controls),
            )
            .into_any_element()
    }

    /// Subtle `+N more` pill shown when more desktop alerts wait behind the visible stack.
    pub(super) fn desktop_alert_overflow_pill(
        &self,
        overflow: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let label = fl!("notifications-overflow-more", count = overflow);
        div()
            .id("desktop-alert-overflow")
            .debug_selector(|| "desktop-alert-overflow".to_owned())
            .occlude()
            .cursor_pointer()
            .self_end()
            .px(px(10.))
            .py(px(4.))
            .rounded(px(999.))
            .border_1()
            .border_color(rgb(mix(self.theme.surface, self.theme.foreground, 18)))
            .bg(rgb(self.theme.surface))
            .hover(|s| s.bg(rgb(self.theme.active)))
            .text_font(&self.config.ui)
            .text_size(px((self.config.ui.size - 1.).max(11.)))
            .font_weight(FontWeight::MEDIUM)
            .text_color(rgb(self.theme.muted))
            .child(SharedString::from(label))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                this.show_notification_history(window, cx);
            }))
            .into_any_element()
    }
}
