//! What the pairing window shows in each phase: the QR with what the phone
//! needs beside it, the approval with the matching code, the code a nearby
//! device agreed on, and the messages that end a pairing.

use super::*;

impl PairingWindow {
    /// The QR with what the phone needs beside it; a placeholder square
    /// until the daemon has answered.
    pub(super) fn pairing_offer(&self, pairing: Option<&Pairing>, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let showing = pairing.and_then(|pairing| match pairing.phase() {
            Phase::Showing { offer, qr, .. } => Some((offer, qr.clone())),
            _ => None,
        });
        let countdown =
            pairing.and_then(|pairing| pairing.countdown(cx.background_executor().now()));
        let square = match &showing {
            Some((_, qr)) => qr_square(qr.clone()).into_any_element(),
            None => div()
                .size(px(QR_SIDE))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(crate::config::corners::CONTROL))
                .bg(rgb(theme.active))
                .child(crate::progress::spinner(
                    "remote-pair-qr-loader",
                    20.,
                    rgb(theme.subtext()),
                ))
                .into_any_element(),
        };
        let details = match &showing {
            Some((offer, _)) => div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(fl!("remote-pair-scan")),
                )
                .child(
                    div()
                        .text_color(rgb(theme.subtext()))
                        .child(fl!("remote-pair-choose-address")),
                )
                .child(self.pairing_selected_address(offer))
                .children(countdown.map(|(left, share)| {
                    div()
                        .debug_selector(|| "remote-pair-countdown".into())
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .text_color(rgb(theme.subtext()))
                        .child(ring(share, crate::menu::accent(theme), rgb(theme.active)))
                        .child(fl!(
                            "remote-pair-countdown",
                            seconds = left.as_secs_f32().ceil() as u64
                        ))
                }))
                .children(self.nearby_hint(cx))
                .children(self.pairing_link(cx))
                .child(self.get_app_link(
                    "remote-pair-get-app",
                    fl!("remote-pair-get-app"),
                    IPHONE_APP,
                ))
                .child(self.get_app_link(
                    "remote-pair-get-android-app",
                    fl!("remote-pair-get-android-app"),
                    ANDROID_APP,
                )),
            None => div()
                .flex()
                .items_center()
                .gap(px(8.))
                .text_color(rgb(theme.subtext()))
                .child(crate::progress::spinner(
                    "remote-pair-asking-loader",
                    14.,
                    crate::menu::accent(theme),
                ))
                .child(fl!("remote-pair-asking")),
        };
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(
                div()
                    .flex()
                    .gap(px(16.))
                    .items_start()
                    .child(div().flex_none().child(square))
                    .child(div().flex_1().min_w_0().child(details)),
            )
            .when_some(showing, |body, (offer, _)| {
                body.child(self.pairing_addresses(offer, cx)).child(
                    div()
                        .debug_selector(|| "remote-pair-fingerprint".into())
                        .text_font(&self.config.terminal)
                        .text_size(px(10.))
                        .text_color(rgb(theme.subtext()))
                        .child(fl!(
                            "remote-pair-fingerprint",
                            fingerprint = crate::notifications::safe_text(&offer.fingerprint, 200)
                        )),
                )
            })
    }

    /// One line on Bluetooth pairing, when the helper reported its radio.
    pub(super) fn nearby_hint(&self, cx: &App) -> Option<Div> {
        let radio = nearby::Station::radio(cx)?;
        let text = match radio {
            nearby::Radio::On if cfg!(target_os = "macos") => fl!("remote-pair-nearby-mac"),
            nearby::Radio::On => fl!("remote-pair-nearby"),
            nearby::Radio::Unauthorized if cfg!(target_os = "macos") => {
                fl!("remote-pair-nearby-allow-mac")
            }
            nearby::Radio::Unauthorized => fl!("remote-pair-nearby-allow"),
            nearby::Radio::Off | nearby::Radio::Unsupported | nearby::Radio::Unknown => {
                return None;
            }
        };
        Some(
            div()
                .debug_selector(|| "remote-pair-nearby".into())
                .text_color(rgb(self.theme.subtext()))
                .child(text),
        )
    }

    /// A link to the page that offers a phone app's beta, so a user who has
    /// no app yet can find it from the dialog that asks for it.
    fn get_app_link(&self, id: &'static str, label: String, url: &'static str) -> Stateful<Div> {
        let theme = &self.theme;
        div()
            .id(id)
            .debug_selector(move || id.into())
            .cursor_pointer()
            .text_color(crate::menu::accent(theme))
            .hover(|s| s.underline())
            .child(label)
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                cx.open_url(url);
            })
    }

    pub(super) fn pairing_claim(
        &self,
        device_name: &str,
        code: &str,
        app: Option<&str>,
        ssh: bool,
        answer: Option<Answer>,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &self.theme;
        let waiting = answer.is_some();
        // The device's name, bold, inside the sentence that asks.
        let device = name(device_name);
        let asks = if ssh {
            fl!("remote-pair-wants-ssh", device = device.clone())
        } else {
            fl!("remote-pair-wants", device = device.clone())
        };
        let bold = asks.find(&device).map(|start| start..start + device.len());
        div()
            .debug_selector(|| "remote-pair-claim".into())
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(div().debug_selector(|| "remote-pair-device".into()).child(
                StyledText::new(asks).with_highlights(bold.map(|range| {
                    (
                        range,
                        HighlightStyle {
                            font_weight: Some(FontWeight::BOLD),
                            ..Default::default()
                        },
                    )
                })),
            ))
            // Approving admits this origin to the daemon's API, so the user
            // sees which app asked: one installed from another computer.
            .when_some(app, |claim, app| {
                claim.child(
                    div()
                        .debug_selector(|| "remote-pair-app".into())
                        .text_color(rgb(theme.subtext()))
                        .child(fl!(
                            "remote-pair-app",
                            app = crate::notifications::safe_text(app, 255)
                        )),
                )
            })
            // Allowing another computer writes `authorized_keys`, so the
            // user is told what Allow does before giving it.
            .when(ssh, |claim| {
                claim.child(
                    div()
                        .debug_selector(|| "remote-pair-ssh".into())
                        .text_color(rgb(theme.subtext()))
                        .child(fl!("remote-pair-ssh")),
                )
            })
            .child(div().text_color(rgb(theme.subtext())).child(if ssh {
                fl!("remote-pair-same-code-computer")
            } else {
                fl!("remote-pair-same-code")
            }))
            .child(
                div()
                    .debug_selector(|| "remote-pair-code".into())
                    .text_font(&self.config.terminal)
                    .text_size(px(28.))
                    .line_height(px(36.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(spaced(code)),
            )
            // A computer opens terminals; the other hosts and the GitHub
            // sign-in are a phone's.
            .children((!ssh).then(|| self.pairing_hosts(!waiting, cx)).flatten())
            .children(
                (!ssh)
                    .then(|| self.pairing_share_github(!waiting, cx))
                    .flatten(),
            )
            .children((!ssh).then(|| self.pairing_fleet(!waiting, cx)).flatten())
            .children(
                ssh.then(|| self.pairing_computer_fleet(&device, !waiting, cx))
                    .flatten(),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .child(
                        button(
                            theme,
                            "remote-pair-deny",
                            fl!("remote-pair-deny"),
                            Tone::Plain,
                            !waiting,
                        )
                        .when(!waiting, |button| {
                            button.on_click(cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                this.answer_pairing(false, cx);
                            }))
                        }),
                    )
                    .child(
                        button(
                            theme,
                            "remote-pair-allow",
                            if waiting {
                                fl!("remote-pair-allowing")
                            } else {
                                fl!("remote-pair-allow")
                            },
                            Tone::Primary,
                            !waiting,
                        )
                        .when(waiting, |button| {
                            button.child(crate::progress::spinner(
                                "remote-pair-allowing-loader",
                                12.,
                                crate::menu::accent(theme),
                            ))
                        })
                        .when(!waiting, |button| {
                            self.explicit_confirmation(button).on_click(cx.listener(
                                |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.answer_pairing(true, cx);
                                },
                            ))
                        }),
                    ),
            )
    }

    /// The code a nearby phone or computer agreed on, before its claim
    /// brings Allow.
    pub(super) fn pairing_nearby_code(&self, code: &str) -> Div {
        let theme = &self.theme;
        div()
            .debug_selector(|| "remote-pair-nearby-code".into())
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(fl!("remote-pair-nearby-code"))
            .child(
                div()
                    .debug_selector(|| "remote-pair-code".into())
                    .text_font(&self.config.terminal)
                    .text_size(px(28.))
                    .line_height(px(36.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(spaced(code)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .text_color(rgb(theme.subtext()))
                    .child(crate::progress::spinner(
                        "remote-pair-nearby-loader",
                        14.,
                        crate::menu::accent(theme),
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(fl!("remote-pair-nearby-next")),
                    ),
            )
    }

    pub(super) fn pairing_message(
        &self,
        title: &str,
        detail: &str,
        action: Option<(&'static str, String, Action)>,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &self.theme;
        div()
            .debug_selector(|| "remote-pair-message".into())
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title.to_owned()),
            )
            .child(
                div()
                    .text_color(rgb(theme.subtext()))
                    .child(detail.to_owned()),
            )
            .children(action.map(|(id, label, action)| {
                div().flex().justify_end().child(
                    button(theme, id, label, Tone::Primary, true).on_click(cx.listener(
                        move |this, _, window, cx| {
                            cx.stop_propagation();
                            match action {
                                Action::Close => window.remove_window(),
                                Action::Restart => this.restart_pairing(cx),
                                Action::Settings => this.open_settings(window, cx),
                            }
                        },
                    )),
                )
            }))
    }
}

/// What a message's button does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Action {
    Close,
    Restart,
    Settings,
}
