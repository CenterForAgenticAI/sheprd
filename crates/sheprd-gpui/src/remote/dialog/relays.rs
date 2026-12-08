//! Before pairing a device while `[remote] relays` is unset, the dialog
//! asks whether to use Sheprd's relays, so the device also reaches this
//! computer from other networks. The answer is saved, Sheprd's relays with
//! their pins or `relays = []`, so it is asked once.
//!
//! It is asked before the daemon is asked for a QR: turning relays on
//! restarts the daemon, which must not happen under a pairing. Enabling
//! waits until the service was changed to run with the saved relays, and
//! the daemon reports them (standing by, as none is needed until a device
//! sends its keys), before the QR is asked for. The report alone is not
//! enough: another computer may have shared the same relays already.
//! Declining changes nothing the daemon runs with, so pairing goes on at
//! once.

use super::*;
use crate::config::remote::{Relay, relay_address, sheprd_relays};
use crate::remote::Health;

/// How long enabling waits for the restarted daemon to report the relays
/// before asking it for a QR anyway; a daemon still down shows why.
const ENABLE_WAIT: Duration = Duration::from_secs(30);

/// Where the dialog stands with the relay question.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RelayAsk {
    /// Decided already, or there is no daemon to pair with.
    Settled,
    /// Asking, before any QR.
    Asking,
    /// Sheprd's relays saved; waiting for the daemon to report them.
    Enabling,
}

impl RelayAsk {
    /// Asks only while the user has not decided and a daemon will pair.
    pub(super) fn when(undecided: bool, pairs: bool) -> Self {
        if undecided && pairs {
            Self::Asking
        } else {
            Self::Settled
        }
    }
}

/// Whether the running daemon reports every relay in `relays`.
fn reported(health: &Health, relays: &[Relay]) -> bool {
    let Health::Running(status) = health else {
        return false;
    };
    relays.iter().all(|relay| {
        status.relays.contains_key(&relay.endpoint)
            || relay_address(&relay.endpoint)
                .is_ok_and(|address| status.relays.contains_key(&address))
    })
}

impl PairingWindow {
    /// The question, or the wait after enabling, in place of the QR.
    pub(super) fn pairing_relays(&self, cx: &mut Context<Self>) -> Option<Div> {
        let dialog = &self.dialog;
        let theme = &self.theme;
        match dialog.relays {
            RelayAsk::Settled => None,
            RelayAsk::Enabling => Some(
                div()
                    .debug_selector(|| "remote-pair-relays-enabling".into())
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(crate::progress::spinner(
                                "remote-pair-relays-loader",
                                14.,
                                crate::menu::accent(theme),
                            ))
                            .child(fl!("remote-pair-relays-enabling")),
                    )
                    .child(
                        div()
                            .text_color(rgb(theme.subtext()))
                            .child(fl!("remote-pair-relays-enabling-detail")),
                    ),
            ),
            RelayAsk::Asking => Some(
                div()
                    .debug_selector(|| "remote-pair-relays".into())
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(fl!("remote-pair-relays-title")),
                    )
                    .child(
                        div()
                            .text_color(rgb(theme.subtext()))
                            .child(fl!("remote-pair-relays-detail")),
                    )
                    .child(
                        div()
                            .text_color(rgb(theme.subtext()))
                            .child(fl!("remote-pair-relays-note")),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(px(8.))
                            .child(
                                button(
                                    theme,
                                    "remote-pair-relays-off",
                                    fl!("remote-pair-relays-off"),
                                    Tone::Plain,
                                    true,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.answer_relays(false, cx);
                                    },
                                )),
                            )
                            .child(
                                button(
                                    theme,
                                    "remote-pair-relays-on",
                                    fl!("remote-pair-relays-on"),
                                    Tone::Primary,
                                    true,
                                )
                                .map(|button| self.explicit_confirmation(button))
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.answer_relays(true, cx);
                                    },
                                )),
                            ),
                    ),
            ),
        }
    }

    /// Saves the answer, then pairs: at once when declined, once the
    /// daemon reports the relays when enabled.
    pub(super) fn answer_relays(&mut self, enable: bool, cx: &mut Context<Self>) {
        let dialog = &mut self.dialog;
        if dialog.relays != RelayAsk::Asking {
            return;
        }
        let relays = if enable { sheprd_relays() } else { Vec::new() };
        if enable {
            dialog.relays = RelayAsk::Enabling;
            dialog._relays_task = Some(Self::wait_for_relays(relays.clone(), cx));
        } else {
            dialog.relays = RelayAsk::Settled;
            self.start_pairing(cx);
        }
        self.save_relays(relays, cx);
        cx.notify();
    }

    /// Starts asking the daemon for a QR, as opening the dialog does when
    /// there is nothing to ask first.
    fn start_pairing(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.dialog.client.clone() else {
            return;
        };
        self.dialog._task = Some(Self::drive_pairing(client, cx));
    }

    /// Waits for the service to run with `relays` and the daemon to report
    /// them, or [`ENABLE_WAIT`], then pairs.
    fn wait_for_relays(relays: Vec<Relay>, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            let deadline = cx.background_executor().now() + ENABLE_WAIT;
            loop {
                cx.background_executor().timer(STEP).await;
                let ready = this.update(cx, |_, cx| {
                    cx.background_executor().now() >= deadline
                        || (Supervisor::applied_relays(cx, &relays)
                            && reported(&Supervisor::health(cx), &relays))
                });
                match ready {
                    Ok(true) => break,
                    Ok(false) => {}
                    Err(_) => return,
                }
            }
            let _ = this.update(cx, |view, cx| {
                let dialog = &mut view.dialog;
                if dialog.relays == RelayAsk::Enabling {
                    dialog.relays = RelayAsk::Settled;
                    view.start_pairing(cx);
                    cx.notify();
                }
            });
        })
    }

    #[cfg(not(test))]
    fn save_relays(&mut self, relays: Vec<Relay>, cx: &mut Context<Self>) {
        use crate::config::{Config, preferences::Preference, remote::Edit};
        let save = move || Config::save_preference(Preference::Remote(Edit::Relays(relays)));
        // The window it was opened from writes and reloads the settings;
        // without one, the write alone, which the config watcher picks up.
        // Never `save_preference`: it drops the write while a theme saves,
        // and the pairing goes on as if the answer were saved.
        match self.owner.upgrade() {
            Some(owner) => owner.update(cx, |view, cx| view.write_preference(save, cx)),
            None => cx
                .background_spawn(async move {
                    if let Err(error) = save() {
                        tracing::warn!(%error, "Could not save the relay choice");
                    }
                })
                .detach(),
        }
    }

    /// Tests keep the answer rather than write the user's settings.
    #[cfg(test)]
    fn save_relays(&mut self, relays: Vec<Relay>, _: &mut Context<Self>) {
        self.dialog.saved_relays.push(relays);
    }
}
