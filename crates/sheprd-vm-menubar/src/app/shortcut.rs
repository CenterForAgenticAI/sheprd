//! The system-wide shortcut on a Mac.

use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState, hotkey::HotKey};

/// The keys that disconnect every agent, by their place on a US keyboard.
const KEYS: &str = "control+alt+super+.";

#[derive(Default)]
pub(crate) struct Shortcut {
    manager: Option<GlobalHotKeyManager>,
    held: Option<HotKey>,
    /// Whether macOS refused the keys, as when another app has them.
    refused: bool,
}

impl Shortcut {
    /// Hears of every press while the keys are held.
    pub(crate) fn presses() -> async_channel::Receiver<()> {
        let (pressed, presses) = async_channel::bounded(1);
        GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
            if event.state == HotKeyState::Pressed {
                let _ = pressed.try_send(());
            }
        }));
        presses
    }

    pub(crate) fn refused(&self) -> bool {
        self.refused
    }

    /// Takes or gives back the keys, as the person chose.
    pub(crate) fn hold(&mut self, wanted: bool) {
        // Once refused, tried again when the person switches it off and on.
        if wanted == (self.held.is_some() || self.refused) {
            return;
        }
        if !wanted {
            self.refused = false;
            if let (Some(manager), Some(held)) = (&self.manager, self.held.take())
                && let Err(error) = manager.unregister(held)
            {
                tracing::warn!(%error, "Cannot give back the shortcut");
            }
            return;
        }
        if self.manager.is_none() {
            self.manager = GlobalHotKeyManager::new()
                .inspect_err(|error| tracing::warn!(%error, "No system-wide shortcuts"))
                .ok();
        }
        self.held = self
            .manager
            .as_ref()
            .zip(KEYS.parse::<HotKey>().ok())
            .and_then(|(manager, keys)| {
                manager
                    .register(keys)
                    .inspect_err(|error| tracing::warn!(%error, "Cannot take the shortcut"))
                    .ok()
                    .map(|()| keys)
            });
        self.refused = self.held.is_none();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shortcut_is_one_macos_can_register() {
        assert!(KEYS.parse::<HotKey>().is_ok());
    }
}
