//! What a herdr-core terminal asks of the window beyond its cells: bells to
//! ring and text to put on the clipboard (OSC 52). Herdr 1 forwards these
//! from its daemon; herdr-core streams raw output, so the app's emulator
//! finds them. Both go through the same paths as Herdr 1's: `[bell]`, its
//! burst limit, quiet hours and the mute of the device the core runs on, and
//! the clipboard toast. A mirror only watches, so what
//! it sees is left to the tab that drives the terminal.

use super::{CoreTerminalView, Host};
use crate::{SheprdWindow, i18n::fl, window::Flash};
use gpui::{Context, Entity, Window};
use sheprd_backend::TerminalNotification;

/// Bells, the latest clipboard write, and the latest OSC 9 / 777 notification
/// a view collected since the window last took them.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Effects {
    pub(crate) bells: u32,
    pub(crate) clipboard: Option<String>,
    pub(crate) notification: Option<TerminalNotification>,
}

impl Effects {
    /// Adds what a newer take found; its clipboard write and notification
    /// replace older ones.
    pub(crate) fn merge(&mut self, newer: Self) {
        self.bells = self.bells.saturating_add(newer.bells);
        if newer.clipboard.is_some() {
            self.clipboard = newer.clipboard;
        }
        if newer.notification.is_some() {
            self.notification = newer.notification;
        }
    }
}

impl SheprdWindow {
    /// Takes new screens from `views` and what they ask of the window, each
    /// with the host whose core runs it while its tab is in sight. A view
    /// whose tab is in another workspace than the one shown keeps its screen
    /// current but rings nothing, nor does one whose host is muted as a
    /// device, as a Herdr daemon's bells are held back; clipboard writes
    /// still land, as Herdr's do from any pane.
    pub(super) fn poll_core_views(
        &mut self,
        views: impl IntoIterator<Item = (Entity<CoreTerminalView>, Option<Host>)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut effects = Effects::default();
        let mut notification_source: Option<String> = None;
        let mut dropped = false;
        for (view, shown) in views {
            let mut taken = view.update(cx, |view, cx| {
                view.poll(window, cx);
                view.take_effects()
            });
            if let Some(error) = view.update(cx, |view, _| view.take_paste_error()) {
                use crate::i18n::Localize as _;
                self.show_flash(Flash::warning(error.localize()), cx);
            }
            dropped |= view.read(cx).take_dropped();
            let muted = |host: &Host| {
                crate::notification_mutes::Mutes::any(cx)
                    .is_some_and(|mutes| mutes.host(host.endpoint()))
            };
            if shown.as_ref().is_none_or(muted) {
                taken.bells = 0;
                taken.notification = None;
            }
            if taken.notification.is_some() {
                // Attribute terminal notifications using only daemon-reported
                // pane/process metadata (never untrusted PTY output such as
                // OSC title) so terminal bytes cannot impersonate app UI.
                let terminal = view.read(cx).terminal().clone();
                notification_source = shown.as_ref().and_then(|host| {
                    let info = self
                        .core_terminals
                        .infos_of(host)
                        .and_then(|infos| infos.named(&terminal))?;
                    info.name
                        .as_deref()
                        .or_else(|| info.foreground.as_ref().map(|p| p.name.as_str()))
                        .map(str::trim)
                        .filter(|name| !name.is_empty())
                        .map(str::to_owned)
                });
            }
            effects.merge(taken);
        }
        // Typing while the connection was away sent nothing: say so once.
        if dropped {
            self.show_flash(Flash::warning(fl!("core-terminals-input-dropped")), cx);
        }
        self.apply_core_effects(effects, notification_source.as_deref(), window, cx);
    }

    /// Rings the bells as `[bell]` asks and writes the clipboard.
    fn apply_core_effects(
        &mut self,
        effects: Effects,
        notification_source: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if effects.bells > 0 && !self.config.notifications.quiet() {
            self.bell
                .queue(u16::try_from(effects.bells).unwrap_or(u16::MAX));
            self.ring_bell(window);
        }
        if self.apply_clipboard_writes(effects.clipboard, cx) {
            cx.notify();
        }
        if let Some(note) = effects.notification
            && !self.config.notifications.quiet()
            && let Some(text) = format_osc_notification(notification_source, note)
        {
            self.show_flash(Flash::hint(text), cx);
        }
    }
}

fn format_osc_notification(source: Option<&str>, note: TerminalNotification) -> Option<String> {
    let message = match note.title {
        Some(title) if !note.body.is_empty() => format!("{title}: {}", note.body),
        Some(title) => title,
        None => note.body,
    };
    if message.is_empty() {
        return None;
    }
    Some(match source.map(str::trim).filter(|s| !s.is_empty()) {
        Some(source) => fl!(
            "core-terminals-osc-notification-source",
            source = source,
            message = message
        ),
        None => fl!("core-terminals-osc-notification", message = message),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn osc_notification_always_attributes_terminal_source() {
        let spoof = TerminalNotification {
            title: Some("Sheprd".into()),
            body: "session expired".into(),
        };
        assert_eq!(
            format_osc_notification(Some("build"), spoof.clone()),
            Some(fl!(
                "core-terminals-osc-notification-source",
                source = "build",
                message = "Sheprd: session expired"
            ))
        );
        assert_eq!(
            format_osc_notification(None, spoof),
            Some(fl!(
                "core-terminals-osc-notification",
                message = "Sheprd: session expired"
            ))
        );
        assert_eq!(
            format_osc_notification(
                Some("shell"),
                TerminalNotification {
                    title: None,
                    body: String::new(),
                },
            ),
            None
        );
    }
}
