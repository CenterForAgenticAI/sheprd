//! Themes that follow the system appearance, written as Ghostty's
//! `light:NAME,dark:NAME`: which side the grid edits, turning following on
//! and off, and showing the side the current appearance calls for.
use super::{Choice, FOLLOW, Scope, SettingsWindow};
use crate::{
    config::{Theme, ThemeName},
    i18n::{Localize, fl},
};
#[cfg(any(target_os = "linux", test))]
use gpui::App;
use gpui::{Context, ScrollStrategy};

/// What a theme is paired with when following starts: the current theme
/// keeps the side its background suits, and these fill the other.
const LIGHT_PAIR: &str = "Catppuccin Latte"; // i18n: data
const DARK_PAIR: &str = "Catppuccin Mocha"; // i18n: data

impl SettingsWindow {
    /// The theme value the next choice builds on: an unsaved draft, else the
    /// saved one, so editing both sides quickly keeps the first edit.
    pub(in crate::settings_window) fn drafted_theme(&self) -> &str {
        self.theme_intent
            .as_ref()
            .filter(|intent| intent.choice.scope == Scope::App)
            .map_or(&self.config.theme, |intent| &intent.choice.name)
    }

    /// The app theme the grid marks as chosen: the edited side of a pair.
    pub(in crate::settings_window) fn edited_theme(&self) -> &str {
        ThemeName::side(&self.config.theme, self.themes.editing_light)
    }

    /// Chosen names the catalog lists even when no theme directory has them.
    pub(super) fn selected_theme_names(&self) -> Vec<String> {
        let mut names = vec![
            ThemeName::side(&self.config.theme, true).to_owned(),
            ThemeName::side(&self.config.theme, false).to_owned(),
        ];
        names.dedup();
        names.retain(|name| name != FOLLOW);
        names
    }

    /// The unadjusted colors for one side of `value`, when they need no disk
    /// read: built-ins, Herdr's prepared palettes, and loaded themes.
    pub(in crate::settings_window) fn prepared_app_theme(
        &self,
        value: &str,
        light: bool,
    ) -> Option<Theme> {
        let name = ThemeName::side(value, light);
        if name == FOLLOW {
            return self.shared.as_ref()?.theme(light).ok();
        }
        Theme::builtin(name).or_else(|| {
            self.theme_cache
                .iter()
                .find(|(cached, _)| cached == name)
                .map(|(_, theme)| theme.clone())
        })
    }

    pub(in crate::settings_window) fn toggle_system_theme(&mut self, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        let light = crate::app::light_appearance(cx);
        let current = self.drafted_theme();
        let name = if ThemeName::follows_system(current) {
            ThemeName::side(current, light).to_owned()
        } else if self.drafted_is_light(cx) {
            ThemeName::system(current, DARK_PAIR)
        } else {
            ThemeName::system(LIGHT_PAIR, current)
        };
        self.themes.editing_light = light;
        self.accept_theme_choice(
            Choice {
                scope: Scope::App,
                name,
            },
            cx,
        );
        self.select_edited_theme(cx);
    }

    /// System: starts a light/dark pair around the current theme.
    pub(in crate::settings_window) fn start_system_theme(&mut self, cx: &mut Context<Self>) {
        if !ThemeName::follows_system(self.drafted_theme()) {
            self.toggle_system_theme(cx);
        }
    }

    /// Light or Dark: while following, stops following and keeps that side as
    /// the single theme. A single theme of the other brightness gives way to
    /// the default theme of the chosen one; a matching one is kept.
    pub(in crate::settings_window) fn use_single_theme(
        &mut self,
        light: bool,
        cx: &mut Context<Self>,
    ) {
        if self.busy() {
            return;
        }
        let current = self.drafted_theme().to_owned();
        let name = if ThemeName::follows_system(&current) {
            ThemeName::side(&current, light).to_owned()
        } else if self.drafted_is_light(cx) == light {
            return;
        } else if light {
            LIGHT_PAIR.to_owned()
        } else {
            DARK_PAIR.to_owned()
        };
        self.themes.editing_light = light;
        self.accept_theme_choice(
            Choice {
                scope: Scope::App,
                name,
            },
            cx,
        );
        self.select_edited_theme(cx);
    }

    pub(in crate::settings_window) fn edit_theme_side(
        &mut self,
        light: bool,
        cx: &mut Context<Self>,
    ) {
        self.themes.editing_light = light;
        self.select_edited_theme(cx);
    }

    pub(in crate::settings_window) fn select_edited_theme(&mut self, cx: &mut Context<Self>) {
        let edited = Choice {
            scope: Scope::App,
            name: ThemeName::side(self.drafted_theme(), self.themes.editing_light).to_owned(),
        };
        if !self.themes.names.contains(&edited.name) && edited.name != FOLLOW {
            self.themes.names.push(edited.name.clone());
            self.themes
                .names
                .sort_by_cached_key(|name| (name.to_lowercase(), name.clone()));
        }
        self.themes.filter(Some(&edited));
        if let Some(index) = self.themes.selected {
            self.themes
                .scroll
                .scroll_to_item(index / self.themes.grid.columns, ScrollStrategy::Center);
        }
        self.request_theme_preview(cx);
    }

    /// Re-resolves a following theme, or a draft of one, when the system
    /// changes appearance. Theme files load on the background executor.
    pub(in crate::settings_window) fn follow_system_appearance(&mut self, cx: &mut Context<Self>) {
        if self.host.is_some() {
            return;
        }
        let light = crate::app::light_appearance(cx);
        if let Some(intent) = &self.theme_intent {
            if intent.choice.scope == Scope::App {
                if !ThemeName::follows_system(&intent.choice.name) || self.theme_light == light {
                    return;
                }
                let theme = self.prepared_app_theme(&intent.choice.name, light);
                // A new revision fences a load already running for the old side.
                self.theme_revision = self.theme_revision.wrapping_add(1);
                self.theme_light = light;
                if let Some(intent) = &mut self.theme_intent {
                    intent.revision = self.theme_revision;
                    intent.theme = theme;
                }
                return;
            }
            if self.config.theme == FOLLOW {
                return;
            }
        }
        if !ThemeName::follows_system(&self.config.theme)
            && self.theme.contrast == self.config.contrast.or_system()
        {
            return;
        }
        if let Some(theme) = self.prepared_app_theme(&self.config.theme, light) {
            self.theme = theme.styled_for(&self.config);
            if self.theme_intent.is_some() {
                self.broadcast_theme(cx);
            }
            return;
        }
        let config = self.config.clone();
        let load = cx
            .background_executor()
            .spawn(async move { config.theme_raw(light).map(|theme| (config.theme, theme)) });
        cx.spawn(async move |this, cx| {
            let result = load.await;
            let _ = this.update(cx, |this, cx| {
                let (value, theme) = match result {
                    Ok(loaded) => loaded,
                    Err(error) => {
                        this.error = Some(fl!(
                            "settings-error-system-appearance",
                            error = error.localize()
                        ));
                        cx.notify();
                        return;
                    }
                };
                let name = ThemeName::side(&value, light);
                if name != FOLLOW {
                    if this.theme_cache.len() == 64 {
                        this.theme_cache.pop_front();
                    }
                    this.theme_cache.push_back((name.to_owned(), theme.clone()));
                }
                if value != this.config.theme
                    || light != crate::app::light_appearance(cx)
                    || this.theme_intent.as_ref().is_some_and(|intent| {
                        intent.choice.scope == Scope::App || this.config.theme == FOLLOW
                    })
                {
                    return;
                }
                this.theme = theme.styled_for(&this.config);
                if this.theme_intent.is_some() {
                    this.broadcast_theme(cx);
                }
                this.sync_appearance(cx);
                this.publish_appearance(cx);
            });
        })
        .detach();
    }
}
/// Refreshes the open Settings window when an asynchronous Linux portal
/// setting (such as High Contrast) changes.
#[cfg(target_os = "linux")]
pub(crate) fn refresh_system_appearance(cx: &mut App) {
    if let Some(handle) = cx
        .try_global::<super::super::SettingsWindowHandle>()
        .and_then(|state| state.window)
    {
        let _ = handle.update(cx, |view, _, cx| view.apply_window_appearance(cx));
    }
}

/// Re-applies the desktop accent color to an open or retained Settings window
/// when `accent = "system"` is configured.
#[cfg(any(target_os = "linux", test))]
pub(crate) fn refresh_system_accent(accent: Option<u32>, cx: &mut App) {
    let Some(model) = cx
        .try_global::<crate::settings_window::SettingsWindowHandle>()
        .and_then(|state| state.model.as_ref())
        .and_then(gpui::WeakEntity::upgrade)
    else {
        return;
    };
    model.update(cx, |view, cx| {
        if view.host.is_none()
            && view.config.accent == crate::config::Accent::System
            && view.theme.system_accent != accent
        {
            view.theme = view.theme.clone().with_accent(accent);
            view.themes.search.update(cx, |input, cx| {
                input.set_appearance(view.config.ui.clone(), view.theme.clone(), cx);
            });
            view.refresh_control_appearance(cx);
            cx.notify();
        }
    });
}
