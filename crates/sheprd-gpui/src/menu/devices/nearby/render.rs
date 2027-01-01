//! Drawing Nearby Sheprd: the computers found, then the code both screens
//! show, then the wait for the other computer's answer.

use super::{Found, NearbySetup, Step, hosts::PendingInspection};
use crate::SheprdWindow;
use crate::fonts::StyledFont;
use crate::i18n::fl;
use crate::remote::nearby::Radio;
use gpui::{prelude::*, *};

impl SheprdWindow {
    pub(in crate::menu) fn render_add_nearby(
        &self,
        compact: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let frame = |pane: Div, cx: &mut Context<Self>| {
            self.add_device_frame(
                "nearby-setup-dialog",
                "nearby-setup-close",
                compact,
                pane,
                cx,
            )
        };
        let Some(setup) = &self.menu.add.nearby_setup else {
            return frame(div(), cx);
        };
        let theme = &self.theme;
        let mut body = div()
            .id("nearby-setup-body")
            .debug_selector(|| "nearby-setup-body".into())
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p(px(16.))
            .flex()
            .flex_col()
            .gap(px(12.));
        let busy_status = |text: String| {
            div()
                .debug_selector(|| "nearby-setup-status".into())
                .flex()
                .items_center()
                .gap(px(8.))
                .text_color(rgb(theme.muted))
                .child(crate::progress::spinner(
                    "nearby-setup-loader",
                    14.,
                    crate::menu::accent(theme),
                ))
                .child(div().flex_1().min_w_0().child(text))
        };
        body = match &setup.step {
            Step::Looking => body
                .child(
                    div()
                        .flex_none()
                        .text_color(rgb(theme.subtext()))
                        .child(fl!("devices-nearby-intro")),
                )
                .child(self.nearby_list(setup, cx))
                .child(self.nearby_link(setup, cx))
                .children(self.nearby_remote_hosts(setup, cx)),
            Step::Connecting(found) | Step::Exchanging(found) => body.child(busy_status(fl!(
                "devices-nearby-connecting",
                computer = found.name.as_str()
            ))),
            Step::Code {
                computer,
                code,
                claimed,
            } => body.child(self.nearby_code(computer, code, nearby_status(computer, *claimed))),
            Step::Inspecting { computer, via } => body.child(busy_status(fl!(
                "devices-nearby-inspecting",
                computer = computer.as_str(),
                via = via.as_str()
            ))),
            Step::ConfirmHostKey(pending) => {
                body.child(self.nearby_confirm_host_key(setup, pending))
            }
            Step::Enrolling { computer, via } => body.child(busy_status(fl!(
                "devices-nearby-enrolling",
                computer = computer.as_str(),
                via = via.as_str()
            ))),
            Step::Saving(name) => body.child(busy_status(fl!(
                "devices-nearby-saving",
                computer = name.as_str()
            ))),
        };
        if let Some(error) = &setup.error {
            body = body.child(
                div()
                    .debug_selector(|| "nearby-setup-error".into())
                    .flex_none()
                    .text_color(crate::menu::danger(theme))
                    .child(error.clone()),
            );
        }
        let confirming = matches!(setup.step, Step::ConfirmHostKey(_));
        let busy = setup.step != Step::Looking && !matches!(setup.step, Step::Saving(_));
        let footer = div()
            .flex_none()
            .p(px(16.))
            .border_t_1()
            .border_color(rgb(theme.active))
            .flex()
            .justify_end()
            .gap(px(8.))
            .when(busy, |footer| {
                footer.child(
                    div()
                        .id("nearby-setup-cancel")
                        .debug_selector(|| "nearby-setup-cancel".into())
                        .p(px(8.))
                        .rounded(px(crate::config::corners::CONTROL))
                        .bg(rgb(theme.active))
                        .cursor_pointer()
                        .child(fl!("devices-nearby-cancel"))
                        .on_click(cx.listener(|this, _, _, cx| this.stop_nearby_pairing(cx))),
                )
            })
            .when(confirming, |footer| {
                footer.child(
                    div()
                        .id("nearby-setup-trust")
                        .debug_selector(|| "nearby-setup-trust".into())
                        .p(px(8.))
                        .rounded(px(crate::config::corners::CONTROL))
                        .bg(rgb(theme.active))
                        .cursor_pointer()
                        .child(fl!("devices-nearby-confirm-host-key-trust"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.confirm_remote_host(cx);
                        })),
                )
            });
        frame(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .child(body)
                .child(footer),
            cx,
        )
    }

    /// Hosts saved on other connected computers, added directly through relays.
    fn nearby_remote_hosts(&self, setup: &NearbySetup, cx: &mut Context<Self>) -> Option<Div> {
        if setup.remote_hosts.is_empty() && setup.remote_searching == 0 {
            return None;
        }
        let theme = &self.theme;
        let mut section = div()
            .debug_selector(|| "nearby-setup-remote-hosts".into())
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(4.))
            .pt(px(12.))
            .border_t_1()
            .border_color(rgb(theme.active))
            .child(
                div()
                    .text_color(rgb(theme.subtext()))
                    .child(fl!("devices-nearby-hosts-heading")),
            );
        for (index, host) in setup.remote_hosts.iter().enumerate() {
            section = section.child(
                div()
                    .id(("nearby-remote-host", index))
                    .debug_selector(move || format!("nearby-remote-host-{index}"))
                    .px(px(8.))
                    .py(px(6.))
                    .rounded(px(crate::config::corners::CONTROL))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(theme.active)))
                    .child(
                        svg()
                            .path("icons/computer.svg")
                            .size(px(self.config.ui.size + 2.))
                            .flex_none()
                            .text_color(rgb(theme.subtext())),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(host.label.clone()),
                    )
                    .child(div().flex_none().text_color(rgb(theme.muted)).child(fl!(
                        "devices-nearby-host-via",
                        host = host.via_label.as_str()
                    )))
                    .child(
                        div()
                            .flex_none()
                            .text_color(rgb(theme.muted))
                            .child(fl!("devices-nearby-host-add")),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.add_remote_host(index, cx);
                    })),
            );
        }
        if setup.remote_searching > 0 {
            section = section.child(
                div()
                    .debug_selector(|| "nearby-setup-remote-checking".into())
                    .text_color(rgb(theme.muted))
                    .child(fl!("devices-nearby-hosts-checking")),
            );
        }
        Some(section)
    }

    /// The computers found, or why none can be.
    fn nearby_list(&self, setup: &NearbySetup, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let mut list = div()
            .debug_selector(|| "nearby-setup-computers".into())
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(2.));
        let note = |text: String| div().text_color(rgb(theme.muted)).child(text);
        if !crate::remote::nearby::SCANS {
            return list.child(note(fl!("devices-nearby-platform-unsupported")));
        }
        match setup.radio {
            Some(Radio::Off) => return list.child(note(fl!("devices-nearby-bluetooth-off"))),
            Some(Radio::Unauthorized) => {
                return list.child(note(fl!("devices-nearby-bluetooth-allow")));
            }
            Some(Radio::Unsupported) => {
                return list.child(note(fl!("devices-nearby-bluetooth-unsupported")));
            }
            Some(Radio::On | Radio::Unknown) | None => {}
        }
        if setup.scanner.is_none() {
            return list.child(note(fl!("devices-nearby-unavailable")));
        }
        if setup.found.is_empty() {
            return list.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .text_color(rgb(theme.muted))
                    .child(crate::progress::spinner(
                        "nearby-setup-looking-loader",
                        13.,
                        rgb(theme.muted),
                    ))
                    .child(fl!("devices-nearby-looking")),
            );
        }
        for (index, found) in setup.found.iter().enumerate() {
            let peripheral = found.peripheral.clone();
            list = list.child(
                div()
                    .id(("nearby-computer", index))
                    .debug_selector(move || format!("nearby-computer-{index}"))
                    .role(Role::Button)
                    .aria_label(fl!(
                        "devices-nearby-pair-named",
                        computer = found.name.as_str()
                    ))
                    .px(px(8.))
                    .py(px(6.))
                    .rounded(px(crate::config::corners::CONTROL))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(theme.active)))
                    .child(
                        svg()
                            .path("icons/computer.svg")
                            .size(px(self.config.ui.size + 2.))
                            .flex_none()
                            .text_color(rgb(theme.subtext())),
                    )
                    .child(div().flex_1().truncate().child(found.name.clone()))
                    .child(
                        div()
                            .text_color(crate::menu::accent(theme))
                            .child(fl!("devices-nearby-pair")),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| this.pair_nearby(&peripheral, cx))),
            );
        }
        list
    }

    /// Prompts the user to paste the target host's out-of-band `SHA256:...`
    /// SSH host key fingerprint without revealing the peer-reported digest, so
    /// a compromised peer cannot trick the user into blindly pinning fabricated
    /// keys.
    fn nearby_confirm_host_key(&self, setup: &NearbySetup, pending: &PendingInspection) -> Div {
        let theme = &self.theme;
        let computer = pending.computer.as_str();
        let host_file = pending
            .fingerprints
            .first()
            .map_or("/etc/ssh/ssh_host_ed25519_key.pub", |key| {
                key.host_file.as_str()
            });
        let kinds = pending
            .fingerprints
            .iter()
            .map(|key| key.kind.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        let login = format!("{} ({}) — {}", pending.host.target, pending.user, kinds);
        div()
            .debug_selector(|| "nearby-setup-confirm-host-key".into())
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(fl!(
                "devices-nearby-confirm-host-key",
                computer = computer,
                via = pending.host.via_label.as_str()
            ))
            .child(
                div()
                    .text_color(rgb(theme.muted))
                    .font_family(self.config.terminal.family.clone())
                    .child(login),
            )
            .child(
                div()
                    .debug_selector(|| "nearby-setup-host-key-input".into())
                    .child(setup.fingerprint.clone()),
            )
            .child(div().text_color(rgb(theme.muted)).child(fl!(
                "devices-nearby-confirm-host-key-hint",
                host_file = host_file,
                computer = computer
            )))
    }

    /// The code both screens show, and `status`, what happens next.
    fn nearby_code(&self, computer: &Found, code: &str, status: String) -> Div {
        let theme = &self.theme;
        // A link's code comes with the claim's answer.
        if code.is_empty() {
            return div()
                .debug_selector(|| "nearby-setup-code".into())
                .flex()
                .items_center()
                .gap(px(8.))
                .text_color(rgb(theme.muted))
                .child(crate::progress::spinner(
                    "nearby-setup-code-loader",
                    14.,
                    crate::menu::accent(theme),
                ))
                .child(div().flex_1().min_w_0().child(status));
        }
        let spaced = match code.split_at_checked(3) {
            Some((first, second)) => format!("{first} {second}"),
            None => code.to_owned(),
        };
        div()
            .debug_selector(|| "nearby-setup-code".into())
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(fl!(
                "devices-nearby-compare",
                computer = computer.name.as_str()
            ))
            .child(
                div()
                    .debug_selector(|| "nearby-setup-digits".into())
                    .text_font(&self.config.terminal)
                    .text_size(px(28.))
                    .line_height(px(36.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(spaced),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .text_color(rgb(theme.muted))
                    .child(crate::progress::spinner(
                        "nearby-setup-code-loader",
                        14.,
                        crate::menu::accent(theme),
                    ))
                    .child(div().flex_1().min_w_0().child(status)),
            )
    }
}

/// What happens next once the code shows: the claim going through the
/// relays, or the other computer's answer once it was asked (`claimed`).
fn nearby_status(computer: &Found, claimed: bool) -> String {
    let computer = computer.name.as_str();
    if claimed {
        fl!("devices-nearby-waiting", computer = computer)
    } else {
        fl!("devices-nearby-claiming", computer = computer)
    }
}
