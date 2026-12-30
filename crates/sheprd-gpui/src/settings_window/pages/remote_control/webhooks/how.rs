//! "How it works" of Receive webhooks: the way a webhook takes from GitHub
//! to this computer, and what the relay between them can and cannot read.
// i18n: migrated

use super::super::{SettingsWindow, ui};
use crate::{
    config::{Theme, corners},
    direction::Logical,
    i18n::fl,
    settings_window::Section,
};
use gpui::{prelude::*, *};

/// The icons of the three stops: GitHub, the relay, and this computer.
const STOPS: [&str; 3] = ["icons/github.svg", "icons/globe.svg", "icons/computer.svg"];

/// One end or stop of the way, and what it does with a webhook.
fn stop(theme: &Theme, icon: &'static str, name: String, does: String) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(4.))
        .px(px(6.))
        .py(px(10.))
        .rounded(px(corners::CONTROL))
        .border_1()
        .border_color(rgb(theme.active))
        .bg(rgb(theme.background))
        .text_center()
        .child(
            svg()
                .path(icon)
                .size(px(22.))
                .flex_none()
                .text_color(rgb(theme.foreground)),
        )
        .child(
            div()
                .text_size(px(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(name),
        )
        .child(small(theme, does))
}

/// The arrow to the next stop, named for what carries the webhook there.
fn arrow(theme: &Theme, carrier: String) -> Div {
    let line = || div().flex_1().h(px(1.)).bg(rgb(theme.muted));
    div()
        .flex_none()
        .w(px(84.))
        .flex()
        .flex_col()
        .items_center()
        .text_center()
        .child(small(theme, carrier))
        .child(
            div().w_full().row().items_center().child(line()).child(
                svg()
                    .path(crate::direction::icon("icons/chevron-right.svg"))
                    .size(px(12.))
                    .flex_none()
                    .text_color(rgb(theme.muted)),
            ),
        )
}

fn small(theme: &Theme, text: String) -> Div {
    div()
        .text_size(px(11.))
        .line_height(px(15.))
        .text_color(rgb(theme.subtext()))
        .child(text)
}

/// A heading over what it says.
fn part(theme: &Theme, title: String, text: String) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
        .child(div().text_color(rgb(theme.subtext())).child(text))
}

impl SettingsWindow {
    pub(super) fn webhooks_how_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        ui::button(
            &self.theme,
            "remote-webhooks-how",
            fl!("settings-webhooks-how"),
            true,
        )
        .on_click(cx.listener(|this, _, window, cx| {
            this.dropdown = None;
            this.remote
                .webhooks_how
                .set(true, crate::motion::now(), false);
            window.focus(&this.focus, cx);
            cx.notify();
        }))
    }

    pub(in crate::settings_window) fn webhooks_how_open(&self) -> bool {
        self.remote.webhooks_how.is_open()
    }

    pub(in crate::settings_window) fn close_webhooks_how(&mut self, cx: &mut Context<Self>) {
        self.remote
            .webhooks_how
            .set(false, crate::motion::now(), false);
        cx.notify();
    }

    /// While it is open, Escape and a fresh Enter close it and no other key
    /// reaches the page behind it.
    pub(in crate::settings_window) fn webhooks_how_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.remote.webhooks_how.is_open() {
            return false;
        }
        match event.keystroke.key.as_str() {
            "escape" => self.close_webhooks_how(cx),
            "enter" if !event.is_held => self.close_webhooks_how(cx),
            _ => {}
        }
        cx.stop_propagation();
        window.prevent_default();
        true
    }

    pub(in crate::settings_window) fn webhooks_how_dialog(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let toggle = self.remote.webhooks_how;
        let now = crate::motion::now();
        let moving = !cfg!(test) && toggle.moving(now);
        if self.section != Section::RemoteControl || !toggle.is_open() && !moving {
            return None;
        }
        if moving {
            window.request_animation_frame();
        }
        let shown = if cfg!(test) { 1. } else { toggle.shown(now) };
        let theme = &self.theme;
        let title = fl!("settings-webhooks-how-title");
        let way = div()
            .debug_selector(|| "remote-webhooks-how-way".into())
            .row()
            .items_center()
            .gap(px(6.))
            .child(stop(
                theme,
                STOPS[0],
                fl!("settings-webhooks-how-github-name"),
                fl!("settings-webhooks-how-github"),
            ))
            .child(arrow(theme, fl!("settings-webhooks-how-webhook")))
            .child(stop(
                theme,
                STOPS[1],
                fl!("settings-webhooks-how-relay-name"),
                fl!("settings-webhooks-how-relay"),
            ))
            .child(arrow(theme, fl!("settings-webhooks-how-connection")))
            .child(stop(
                theme,
                STOPS[2],
                fl!("settings-webhooks-how-computer-name"),
                fl!("settings-webhooks-how-computer"),
            ));
        let panel = div()
            .id("remote-webhooks-how-dialog")
            .debug_selector(|| "remote-webhooks-how-dialog".into())
            .role(Role::Dialog)
            .aria_label(title.clone())
            .relative()
            .occlude()
            .w_full()
            .max_w(px(580.))
            .max_h_full()
            .overflow_y_scroll()
            .mt(px(12. * (1. - shown)))
            .opacity(shown)
            .p(px(18.))
            .flex()
            .flex_col()
            .gap(px(14.))
            .rounded(px(corners::PANEL))
            .border_1()
            .border_color(rgb(theme.active))
            .bg(rgb(theme.surface))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(16.))
                    .line_height(px(22.))
                    .child(title),
            )
            .child(way)
            .child(part(
                theme,
                fl!("settings-webhooks-how-reads"),
                fl!("settings-webhooks-how-reads-text"),
            ))
            .child(part(
                theme,
                fl!("settings-webhooks-how-never"),
                fl!("settings-webhooks-how-never-text"),
            ))
            .child(part(
                theme,
                fl!("settings-webhooks-how-zone"),
                fl!("settings-webhooks-how-zone-text"),
            ))
            .child(part(
                theme,
                fl!("settings-webhooks-how-stop"),
                fl!("settings-webhooks-how-stop-text"),
            ))
            .child(
                div().row().justify_end().child(
                    ui::primary_button(
                        theme,
                        "remote-webhooks-how-close",
                        fl!("settings-webhooks-how-close"),
                        true,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.close_webhooks_how(cx))),
                ),
            );
        Some(
            div()
                .absolute()
                .inset_0()
                .occlude()
                .p(px(24.))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .id("remote-webhooks-how-scrim")
                        .absolute()
                        .inset_0()
                        .bg(rgb(0).opacity(0.34 * shown))
                        .on_click(cx.listener(|this, _, _, cx| this.close_webhooks_how(cx))),
                )
                .child(panel),
        )
    }
}

#[cfg(test)]
mod tests {
    use gpui::AssetSource;

    /// An icon the app does not carry draws as nothing.
    #[test]
    fn every_stop_has_its_icon() {
        for icon in super::STOPS {
            assert!(
                crate::icons::Icons
                    .load(icon)
                    .is_ok_and(|svg| svg.is_some()),
                "{icon}"
            );
        }
    }
}
