//! Asking for another machine's password when its Linux package install
//! waits for one: Sheprd there shows the system authentication prompt on
//! its own screen, where no one may be. The user types the password here,
//! and it goes over this window's connection to that machine's `sheprd
//! update install --password-stdin`, on stdin, never on a command line. It
//! is kept nowhere, and the field is wiped once sent or closed.
//!
//! An update started from this window asks once by itself as soon as the
//! machine waits; otherwise, and after closing the prompt, the host's
//! Password pill opens it. "Don't ask again" has the machine add a system
//! rule that lets its user install signed Sheprd updates without one.
// i18n: migrated

use super::{Dialog, Install, Phase, fetch};
use crate::{
    SheprdWindow,
    automations::Machine,
    i18n::{Localize, fl},
    menu::Page,
    search_input::SearchInput,
};
use gpui::{prelude::*, *};
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

/// How long after a password is sent the machine may still report the wait
/// it answered: `sudo` pauses after a wrong one, then the helper reports.
const QUIET: Duration = Duration::from_secs(8);

/// The open password field.
pub(crate) struct PasswordPrompt {
    pub(super) input: Entity<SearchInput>,
    remember: bool,
}

impl super::HostUpdate {
    /// Whether the machine's install waits for its password now.
    pub(super) fn waits_for_password(&self) -> Option<Phase> {
        self.remote()
            .map(|remote| remote.phase)
            .filter(|phase| matches!(phase, Phase::Authorizing | Phase::Rejected))
    }

    /// Whether this window should ask for the password by itself now: an
    /// update it started waits, it has not asked since, and a password it
    /// sent has had time to be answered.
    fn prompt_due(&self, now: Instant) -> bool {
        self.waits_for_password().is_some()
            && self.install.as_ref().is_some_and(|install| {
                install.failed.is_none()
                    && !install.asked
                    && install.quiet_until.is_none_or(|until| now >= until)
            })
    }
}

impl SheprdWindow {
    /// Called on each tick: asks for the password an update started here
    /// waits for, unless another page holds the window.
    pub(super) fn prompt_remote_passwords(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.menu.page.is_some() {
            return;
        }
        let now = Instant::now();
        let due = self
            .remote_updates
            .hosts
            .iter()
            .find(|host| host.prompt_due(now))
            .map(|host| host.machine.clone());
        if let Some(machine) = due
            && self.ask_remote_password(&machine, window, cx)
        {
            cx.notify();
        }
    }

    /// Opens the password prompt for `machine`. Whether it opened.
    pub(crate) fn ask_remote_password(
        &mut self,
        machine: &Machine,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(host) = self.remote_updates.host_mut(machine) else {
            return false;
        };
        if let Some(install) = host.install.as_mut() {
            install.asked = true;
        }
        if self.menu.page.is_some() || !self.open_menu(window, cx) {
            return false;
        }
        let input = cx.new(SearchInput::new);
        input.update(cx, |input, cx| {
            input.set_masked(true, cx);
            input.set_placeholder_with(|| fl!("remote-update-password-placeholder"), cx);
            input.set_label(&fl!("remote-update-password-label"), cx);
            input.set_appearance(self.config.ui.clone(), self.theme.clone(), cx);
        });
        let focus = input.read(cx).focus.clone();
        window.focus(&focus, cx);
        self.remote_updates.password = Some(PasswordPrompt {
            input,
            remember: false,
        });
        self.remote_updates.dialog = Some(Dialog::Password(machine.clone()));
        self.menu.page = Some(Page::RemoteUpdate);
        true
    }

    /// Whether the password field has the keys, which it edits itself.
    pub(crate) fn remote_password_focused(&self, window: &Window, cx: &App) -> bool {
        self.menu.page == Some(Page::RemoteUpdate)
            && self
                .remote_updates
                .password
                .as_ref()
                .is_some_and(|prompt| prompt.input.read(cx).focus.is_focused(window))
    }

    /// Closes the prompt and wipes what was typed.
    pub(crate) fn close_remote_password(&mut self, cx: &mut App) {
        if let Some(prompt) = self.remote_updates.password.take() {
            prompt.input.update(cx, |input, cx| input.clear_secret(cx));
        }
        if matches!(self.remote_updates.dialog, Some(Dialog::Password(_))) {
            self.remote_updates.dialog = None;
        }
    }

    /// Sends the typed password to the machine, which hands it to the
    /// install that waits, and follows that install.
    pub(super) fn send_remote_password(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Dialog::Password(machine)) = self.remote_updates.dialog.clone() else {
            return;
        };
        let Some(prompt) = self.remote_updates.password.as_ref() else {
            return;
        };
        let mut line = Zeroizing::new(prompt.input.read(cx).text().as_bytes().to_vec());
        if line.is_empty() {
            return;
        }
        line.push(b'\n');
        let args = if prompt.remember {
            fetch::INSTALL_REMEMBER
        } else {
            fetch::INSTALL_PASSWORD
        };
        self.close_remote_password(cx);
        self.dismiss_menu(window, cx);
        let cancelled = self.remote_updates.cancelled.clone();
        let Some(host) = self.remote_updates.host_mut(&machine) else {
            return;
        };
        let now = Instant::now();
        let from = host.remote().and_then(|remote| remote.current.clone());
        let install = host.install.get_or_insert_with(|| Install::new(from, now));
        // Give the resumed install a fresh deadline even if the original
        // request timed out while the user was away.
        install.started = now;
        install.failed = None;
        install.asked = false;
        install.quiet_until = Some(now + QUIET);
        install.seen_working = true;
        let script_host = host.host.clone();
        let work = cx
            .background_executor()
            .spawn(async move { fetch::run_with(&script_host, args, &line, &cancelled) });
        cx.spawn(async move |this, cx| {
            let answer = work.await;
            let _ = this.update(cx, |this, cx| {
                if let Some(host) = this.remote_updates.host_mut(&machine) {
                    let now = Instant::now();
                    match answer {
                        Ok(remote) => {
                            host.read = Some(Ok(remote));
                            host.read_at = Some(now);
                            host.last = Some(now);
                        }
                        Err(error) => {
                            if let Some(install) = host.install.as_mut() {
                                install.failed = Some(std::sync::Arc::new(error));
                            }
                        }
                    }
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn render_remote_password(&self, machine: Machine, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let (Some(host), Some(prompt)) = (
            self.remote_updates.host(&machine),
            self.remote_updates.password.as_ref(),
        ) else {
            return div();
        };
        let label = host.label.as_str();
        let rejected = host.waits_for_password() == Some(Phase::Rejected);
        let remember = prompt.remember;
        let failed = host
            .install
            .as_ref()
            .and_then(|install| install.failed.clone());
        div()
            .debug_selector(|| "remote-update-password".into())
            .flex()
            .flex_col()
            .child(
                div()
                    .p(px(8.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(fl!("remote-update-password-title", host = label)),
            )
            .child(
                div()
                    .px(px(8.))
                    .py(px(4.))
                    .child(fl!("remote-update-password-body", host = label)),
            )
            .when(rejected, |dialog| {
                dialog.child(
                    div()
                        .debug_selector(|| "remote-update-password-rejected".into())
                        .px(px(8.))
                        .py(px(4.))
                        .text_color(rgb(theme.ink(0xe06c75)))
                        .child(fl!("remote-update-password-rejected")),
                )
            })
            .when_some(failed, |dialog, error| {
                dialog.child(
                    div()
                        .px(px(8.))
                        .py(px(4.))
                        .text_color(rgb(theme.ink(0xe06c75)))
                        .child(error.localize()),
                )
            })
            .child(div().px(px(8.)).py(px(4.)).child(prompt.input.clone()))
            .child(
                div()
                    .id("remote-update-password-remember")
                    .debug_selector(|| "remote-update-password-remember".into())
                    .flex()
                    .items_start()
                    .gap(px(8.))
                    .px(px(8.))
                    .py(px(6.))
                    .cursor_pointer()
                    .child(crate::toggles::checkbox(theme, 14., remember))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .child(fl!("remote-update-password-remember", host = label))
                            .child(
                                div()
                                    .text_color(rgb(theme.muted))
                                    .child(fl!("remote-update-password-remember-note")),
                            ),
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        if let Some(prompt) = this.remote_updates.password.as_mut() {
                            prompt.remember = !prompt.remember;
                        }
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(8.))
                    .p(px(8.))
                    .child(
                        super::dialog::dialog_button(
                            theme,
                            "remote-update-password-send",
                            fl!("remote-update-password-send"),
                            true,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            cx.stop_propagation();
                            this.send_remote_password(window, cx);
                        })),
                    )
                    .child(
                        super::dialog::dialog_button(
                            theme,
                            "remote-update-password-cancel",
                            fl!("remote-update-cancel"),
                            false,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            cx.stop_propagation();
                            this.close_remote_password(cx);
                            this.dismiss_menu(window, cx);
                        })),
                    ),
            )
    }
}

#[cfg(test)]
mod tests;
