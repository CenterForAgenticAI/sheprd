// i18n: migrated
//! Rendering of the sidebar host header's context sheet: the header with its
//! live power switch for pausable devices, the grouped action rows with
//! right-aligned switches, and the removal confirmation page.

use super::{Action, Focus, HostApp, HostMenu, removal_note, remove_label};
use crate::i18n::fl;
use crate::{SheprdWindow, config::KeybindingSource, menu::Page};
use gpui::{prelude::*, *};

/// Compact pill switch height for the sheet header and toggle rows.
const SWITCH_HEIGHT: f32 = 18.;

impl SheprdWindow {
    pub(in crate::menu) fn render_host_menu(&self, cx: &mut Context<Self>) -> Div {
        let Some(host) = &self.menu.host else {
            return div();
        };
        let theme = &self.theme;
        let mut body = div().flex().flex_col();
        if self.menu.page == Some(Page::Host) {
            let paused = self.device_paused(&host.id);
            let active_route = self
                .endpoints
                .iter()
                .find(|endpoint| endpoint.id == host.id)
                .and_then(|endpoint| endpoint.routes.as_ref());
            let route_badge = if paused {
                Some(fl!("host-menu-paused-badge"))
            } else {
                active_route.map(|routes| routes.active_badge())
            };
            let header_subtitle = if paused {
                fl!("host-menu-paused-subtitle")
            } else if let Some(routes) = active_route {
                let badge = routes.active_badge();
                if host.session == "default" || host.session.is_empty() {
                    fl!(
                        "host-menu-header-route",
                        route = badge,
                        target = routes.active.as_str()
                    )
                } else {
                    fl!(
                        "host-menu-header-route-session",
                        route = badge,
                        target = routes.active.as_str(),
                        session = host.session.as_str()
                    )
                }
            } else if !host.target.is_empty() {
                format!("{} · {}", host.target, host.session) // i18n: data
            } else {
                String::new()
            };
            // Name the device first, so the destructive row below cannot be
            // mistaken for acting on another host.
            body = body.child(self.render_host_header(host, paused, header_subtitle, cx));

            let server_keys = self.config.keybinding_source(&host.id) == KeybindingSource::Server;
            let device_theme = self.device_theme_value(&host.id).map(str::to_owned);
            let muted =
                crate::notification_mutes::Mutes::of(cx).is_some_and(|mutes| mutes.host(&host.id));
            let others_paused = self.remote_devices_paused().unwrap_or(false);
            let actions = host.actions();
            for (index, &(action, message)) in actions.iter().enumerate() {
                let prev_toggle = index > 0 && actions[index - 1].0.is_toggle();
                if index > 0 && action.is_toggle() != prev_toggle {
                    body = body.child(div().h(px(1.)).mx(px(8.)).my(px(4.)).bg(rgb(theme.active)));
                }
                let app = (action == Action::App).then(|| self.host_app(&host.id));
                let label = if app.is_some_and(HostApp::can_start) {
                    fl!("host-menu-app-start")
                } else {
                    crate::i18n::message(message, &[])
                };
                let toggle = match action {
                    Action::Mute => Some(muted),
                    Action::PauseOthers => Some(others_paused),
                    Action::ServerKeybindings => Some(server_keys),
                    _ => None,
                };
                body = body.child(
                    div()
                        .id(("host-menu-action", index))
                        .debug_selector(move || format!("host-menu-{index}"))
                        .min_h(px(self.config.ui.line_height() + 12.))
                        .px(px(8.))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .cursor_pointer()
                        .when(action == Action::Remove, |row| {
                            row.text_color(crate::menu::danger(theme))
                        })
                        .when(host.selected == Some(Focus::Action(index)), |row| {
                            row.bg(rgb(theme.active))
                        })
                        .hover(|row| row.bg(rgb(theme.active)))
                        .child(
                            div()
                                .debug_selector(move || format!("host-menu-label-{index}"))
                                .min_w_0()
                                .truncate()
                                .child(label),
                        )
                        .when_some(toggle, |row, checked| {
                            row.child(
                                div()
                                    .debug_selector(move || format!("host-menu-switch-{index}"))
                                    .ml_auto()
                                    .flex_none()
                                    .child(crate::toggles::switch(theme, SWITCH_HEIGHT, checked)),
                            )
                        })
                        .when_some(
                            route_badge.clone().filter(|_| action == Action::Route),
                            |row, badge| {
                                row.child(
                                    div()
                                        .debug_selector(|| "host-menu-route".into())
                                        .ml_auto()
                                        .min_w_0()
                                        .truncate()
                                        .text_color(rgb(theme.muted))
                                        .child(badge),
                                )
                            },
                        )
                        .when_some(app.map(HostApp::text), |row, state| {
                            row.child(
                                div()
                                    .debug_selector(|| "host-menu-app".into())
                                    .ml_auto()
                                    .min_w_0()
                                    .truncate()
                                    .text_color(rgb(theme.muted))
                                    .child(state),
                            )
                        })
                        .when_some(
                            device_theme.clone().filter(|_| action == Action::Theme),
                            |row, name| {
                                row.child(
                                    div()
                                        .debug_selector(|| "host-menu-theme".into())
                                        .ml_auto()
                                        .min_w_0()
                                        .truncate()
                                        .text_color(rgb(theme.muted))
                                        .child(name),
                                )
                            },
                        )
                        .on_hover(cx.listener(move |this, hovered, _, cx| {
                            if *hovered && let Some(host) = &mut this.menu.host {
                                host.selected = Some(Focus::Action(index));
                                cx.notify();
                            }
                        }))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.activate_host_menu(action, window, cx)
                        })),
                );
                // Opting in never silently changes nothing: say why the
                // device is still on local keys.
                if let Some(error) = (action == Action::ServerKeybindings)
                    .then(|| self.server_keybindings_error(&host.id))
                    .flatten()
                {
                    body = body.child(
                        // No width of its own, so the labels set the menu's
                        // width and the message wraps inside it.
                        div()
                            .debug_selector(|| "host-menu-keybindings-error".into())
                            .w_0()
                            .min_w_full()
                            .px(px(8.))
                            .pb(px(4.))
                            .text_size(px(self.config.ui.size * 0.85))
                            .text_color(rgb(theme.muted))
                            .child(fl!(
                                "host-menu-local-keybindings",
                                error = error.to_string()
                            )),
                    );
                }
            }
            return body.child(self.render_forwards(host, cx));
        }
        if self.menu.page == Some(Page::RenameDevice) {
            return self.render_rename_device(host, cx);
        }
        if self.menu.page == Some(Page::ForwardPort) {
            return self.render_forward_port(host, cx);
        }
        if self.menu.page == Some(Page::DeviceRoute) {
            return self.render_device_routes(host, cx);
        }
        if self.menu.page == Some(Page::DeviceTheme) {
            return self.render_device_theme(host, cx);
        }
        if self.menu.page == Some(Page::DeviceTags) {
            return self.render_device_tags(host, cx);
        }
        self.render_remove_device(host, body, cx)
    }

    fn render_host_header(
        &self,
        host: &HostMenu,
        paused: bool,
        subtitle: String,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &self.theme;
        let can_pause = host.can_pause();
        // No width of its own, so a long name or target ends with "…" instead
        // of widening the menu past its actions.
        div()
            .debug_selector(|| "host-menu-header".into())
            .w_0()
            .min_w_full()
            .px(px(8.))
            .pt(px(4.))
            .pb(px(8.))
            .mb(px(4.))
            .border_b_1()
            .border_color(rgb(theme.active))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .min_w_0()
                    .when(can_pause, |row| {
                        let dot = if paused {
                            theme.muted
                        } else {
                            crate::menu::online(theme)
                        };
                        row.child(div().size(px(8.)).flex_none().rounded_full().bg(rgb(dot)))
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate()
                            .child(host.label.clone()),
                    )
                    .when(can_pause, |row| {
                        let hint = SharedString::from(if paused {
                            fl!("host-menu-resume")
                        } else {
                            fl!("host-menu-pause")
                        });
                        let (foreground, surface) = (theme.foreground, theme.surface);
                        let pause_focused = host.selected == Some(Focus::Pause);
                        row.child(
                            div()
                                .id("host-menu-pause-switch")
                                .debug_selector(|| "host-menu-pause-switch".into())
                                .flex_none()
                                .rounded_full()
                                .p(px(2.))
                                .border_1()
                                .border_color(if pause_focused {
                                    rgb(theme.primary())
                                } else {
                                    rgba(0x0000_0000)
                                })
                                .cursor_pointer()
                                .child(crate::toggles::switch_with_track(
                                    theme,
                                    SWITCH_HEIGHT,
                                    !paused,
                                    crate::menu::online(theme),
                                ))
                                .tooltip(move |_, cx| {
                                    cx.new(|_| crate::menu::SettingsHint {
                                        text: hint.clone(),
                                        foreground,
                                        surface,
                                    })
                                    .into()
                                })
                                .on_hover(cx.listener(|this, hovered, _, cx| {
                                    if *hovered && let Some(host) = &mut this.menu.host {
                                        host.selected = Some(Focus::Pause);
                                        cx.notify();
                                    }
                                }))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.activate_host_menu(Action::Pause, window, cx)
                                })),
                        )
                    }),
            )
            .when(!subtitle.is_empty(), |header| {
                header.child(
                    div()
                        .text_size(px(self.config.ui.size * 0.85))
                        .text_color(rgb(theme.muted))
                        .truncate()
                        .child(subtitle),
                )
            })
    }

    fn render_remove_device(&self, host: &HostMenu, body: Div, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let github = self.host_has_github(&host.id);
        body.debug_selector(|| "remove-device".into())
            .p(px(8.))
            .gap(px(12.))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(fl!("host-menu-remove-title")),
            )
            .child(
                div()
                    .text_color(rgb(theme.subtext()))
                    .child(removal_note(host)),
            )
            .children(self.unsynced_note(host))
            .when(github, |body| {
                body.child(
                    div()
                        .id("remove-device-github")
                        .debug_selector(|| "remove-device-github".into())
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .cursor_pointer()
                        .child(crate::toggles::checkbox(
                            theme,
                            self.config.ui.size + 2.,
                            host.forget_github,
                        ))
                        .child(fl!("host-menu-remove-github"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(host) = &mut this.menu.host {
                                host.forget_github = !host.forget_github;
                                cx.notify();
                            }
                        })),
                )
            })
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .children(self.remove_only_button(host, cx))
                    .child(
                        div()
                            .id("remove-device-cancel")
                            .p(px(6.))
                            .cursor_pointer()
                            .child(fl!("host-menu-cancel"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                tracing::info!(category = "device_remove", "Remove cancelled");
                                this.dismiss_menu(window, cx)
                            })),
                    )
                    .child(
                        div()
                            .id("remove-device-submit")
                            .debug_selector(|| "remove-device-submit".into())
                            .p(px(6.))
                            .rounded(px(crate::config::corners::CONTROL))
                            .bg(rgb(theme.active))
                            .text_color(crate::menu::danger(theme))
                            .cursor_pointer()
                            .child(remove_label(host))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.confirm_remove_device(window, cx)
                            })),
                    ),
            )
    }
}
