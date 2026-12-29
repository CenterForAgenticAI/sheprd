//! System appearance synchronization and publishing for the Settings window.
// i18n: migrated
use super::{SettingsWindow, apply_theme_draft, themes};
use crate::{
    i18n::{Localize, fl},
    window::main_window::MainWindow,
};
use gpui::{Context, WindowAppearance};

impl SettingsWindow {
    pub(super) fn apply_window_appearance(&mut self, cx: &mut Context<Self>) {
        self.follow_system_appearance(cx);
        self.sync_appearance(cx);
        self.drive_theme_intent(cx);
        self.publish_appearance(cx);
    }

    pub(super) fn sync_appearance(&mut self, cx: &mut Context<Self>) {
        if self.host.is_none()
            && self.config.theme == themes::FOLLOW
            && self.theme_intent.is_none()
            && let Some(shared) = &self.shared
        {
            let light = matches!(
                cx.window_appearance(),
                WindowAppearance::Light | WindowAppearance::VibrantLight
            );
            match shared.theme(light) {
                Ok(theme) => self.theme = theme.styled_for(&self.config),
                Err(error) => {
                    self.error = Some(fl!(
                        "settings-error-system-appearance",
                        error = error.localize()
                    ));
                }
            }
        }
        // The theme browser owns its unsaved preview; changing system chrome
        // preserves its selected choice instead of selecting the applied theme.
        self.sync_theme_browser(cx);
        self.sync_controls(cx);
        cx.notify();
    }

    pub(super) fn publish_appearance(&self, cx: &mut Context<Self>) {
        // An in-flight load/save will publish its validated result. In
        // particular, initial source chrome may still be a picker preview.
        if self.busy() || self.host.is_some() {
            return;
        }
        let previous = cx.try_global::<crate::app::InitialAppearance>();
        let keys_changed =
            previous.is_none_or(|previous| previous.config.keybindings != self.config.keybindings);
        let menus_changed =
            previous.is_some_and(|previous| crate::menus::changed(&previous.config, &self.config));
        // Future windows inherit an explicit Settings draft, but not a main
        // picker's cancellable hover preview. Logs follow live appearance.
        let previewing = MainWindow::all(cx).into_iter().any(|window| {
            window.read(cx).map_or(true, |source| {
                source.menu.page == Some(crate::menu::Page::Themes) || source.theme_save_in_flight()
            })
        });
        let mut appearance = crate::app::InitialAppearance {
            config: self.config.clone(),
            theme: self.theme.clone(),
            error: None,
        };
        apply_theme_draft(&mut appearance.config, &mut appearance.theme, cx);
        cx.set_global(appearance);
        if !previewing {
            crate::log_window::set_appearance(&self.config, &self.theme, cx);
        }
        if keys_changed {
            crate::actions::rebind_keys(cx);
        } else if menus_changed {
            crate::menus::install(cx);
        }
    }
}
