//! Desktop pairing starts remote control and defaults an unset relay list
//! in one write. A CLI request still needs the user's choice. Wait for the
//! service change before requesting a QR, as a restart invalidates it.

use super::*;
use crate::config::{
    preferences::Preference,
    remote::{Edit, Relay, relay_address, sheprd_relays},
};
use crate::remote::Health;

const ENABLE_WAIT: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Setup {
    Ready,
    Asking,
    Starting,
    Failed(Choice),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Choice {
    /// The settings are already saved. Reopening or retrying must not write them.
    Existing,
    Desktop,
    Public,
    Local,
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
    pub(super) fn prepare_pairing(&mut self, desktop: bool, cx: &mut Context<Self>) {
        let remote = &self.config.remote;
        if desktop && (!remote.enabled || remote.relays_undecided()) {
            self.apply_setup(Choice::Desktop, cx);
        } else if remote.relays_undecided() {
            self.dialog.setup = Setup::Asking;
        } else {
            self.apply_setup(Choice::Existing, cx);
        }
    }

    pub(super) fn pairing_setup(&self, cx: &mut Context<Self>) -> Option<Div> {
        let dialog = &self.dialog;
        let theme = &self.theme;
        match dialog.setup {
            Setup::Ready | Setup::Failed(_) => None,
            Setup::Starting => Some(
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
                            .child(fl!("remote-pair-starting")),
                    )
                    .child(
                        div()
                            .text_color(rgb(theme.subtext()))
                            .child(fl!("remote-pair-starting-detail")),
                    ),
            ),
            Setup::Asking => Some(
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
                                        this.apply_setup(Choice::Local, cx);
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
                                        this.apply_setup(Choice::Public, cx);
                                    },
                                )),
                            ),
                    ),
            ),
        }
    }

    pub(super) fn apply_setup(&mut self, choice: Choice, cx: &mut Context<Self>) {
        if self.dialog.setup == Setup::Starting {
            return;
        }
        if matches!(self.dialog.setup, Setup::Failed(_)) && Supervisor::failure(cx).is_some() {
            Supervisor::retry(cx);
        }
        // A reopened dialog can see the saved settings before the service
        // has applied them. Keep the fast path only for a ready daemon.
        if choice == Choice::Existing && self.advance_setup(choice, false, cx) {
            return;
        }
        self.dialog.setup = Setup::Starting;
        cx.notify();
        let saved = match choice {
            Choice::Existing => Task::ready(Ok(())),
            Choice::Desktop => self.save_setup(Preference::PairDevice, cx),
            Choice::Public => {
                self.save_setup(Preference::Remote(Edit::Relays(sheprd_relays())), cx)
            }
            Choice::Local => self.save_setup(Preference::Remote(Edit::Relays(Vec::new())), cx),
        };
        self.dialog._relays_task = Some(cx.spawn(async move |this, cx| {
            if let Err(error) = saved.await {
                let _ = this.update(cx, |view, cx| {
                    view.setup_failed(choice, error.to_string(), cx)
                });
                return;
            }
            let deadline = cx.background_executor().now() + ENABLE_WAIT;
            loop {
                let expired = cx.background_executor().now() >= deadline;
                let done = this.update(cx, |view, cx| view.advance_setup(choice, expired, cx));
                if !matches!(done, Ok(false)) {
                    return;
                }
                cx.background_executor().timer(STEP).await;
            }
        }));
    }

    /// Returns true once startup either produced a pairing request or failed.
    fn advance_setup(&mut self, choice: Choice, expired: bool, cx: &mut Context<Self>) -> bool {
        if let Some(relays) = Supervisor::applied_relays(cx)
            && (choice != Choice::Existing || Some(relays) == self.config.remote.relays.as_deref())
        {
            if let Some(error) = Supervisor::failure(cx) {
                self.setup_failed(choice, error.to_string(), cx);
                return true;
            }
            // An older daemon may not report its relay list.
            let health = Supervisor::health(cx);
            if reported(&health, relays) || (expired && matches!(health, Health::Running(_))) {
                self.start_pairing(cx);
                return true;
            }
        }
        if expired {
            self.setup_failed(choice, fl!("remote-pair-start-timeout"), cx);
        }
        expired
    }

    fn setup_failed(&mut self, choice: Choice, message: String, cx: &mut Context<Self>) {
        self.dialog.setup = Setup::Failed(choice);
        self.dialog.pairing = Pairing::failed(message);
        cx.notify();
    }

    fn start_pairing(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.dialog.client.clone() else {
            return;
        };
        self.dialog.setup = Setup::Ready;
        self.dialog._task = Some(Self::drive_pairing(client, cx));
        cx.notify();
    }

    #[cfg(not(test))]
    fn save_setup(&mut self, edit: Preference, cx: &mut Context<Self>) -> Task<crate::Result<()>> {
        // The supervisor follows the file independently of the opening window.
        cx.background_spawn(async move { Config::save_preference(edit) })
    }

    #[cfg(test)]
    fn save_setup(&mut self, edit: Preference, _: &mut Context<Self>) -> Task<crate::Result<()>> {
        self.dialog.saved_setup.push(edit);
        Task::ready(Ok(()))
    }
}
