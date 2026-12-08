//! GitHub tab inside Settings > Providers: displays live sign-in state from
//! the main window's GitHub auth, supports browser device flow, pasted personal
//! access tokens, sign out, and jumping to the full multi-account GitHub menu.
// i18n: migrated

use super::{
    action_row, clickable_button, feedback_banner, labeled_input, provider_input, status_pill,
};
use crate::{
    config::{Config, Theme},
    direction::Logical,
    i18n::fl,
    search_input::SearchInput,
    settings_window::{SettingsWindow, ui},
};
use gpui::{prelude::*, *};
use secrecy::SecretString;

#[derive(Default)]
pub(super) struct GitHubProvider {
    token_input: Option<Entity<SearchInput>>,
    message: Option<String>,
    error: Option<String>,
}

impl GitHubProvider {
    pub(super) fn sync_appearance(&self, config: &Config, theme: &Theme, cx: &mut App) {
        if let Some(input) = &self.token_input {
            input.update(cx, |input, cx| {
                input.set_appearance(config.ui.clone(), theme.clone(), cx);
            });
        }
    }
}

impl SettingsWindow {
    pub(super) fn ensure_github_provider(&mut self, cx: &mut Context<Self>) {
        if self.providers.github.token_input.is_none() {
            let input = provider_input(
                || fl!("settings-providers-github-token-placeholder"),
                "",
                true,
                &self.config,
                &self.theme,
                cx,
            );
            self.providers.github.token_input = Some(input);
        }
    }

    pub(super) fn render_github_provider(&self, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let (connected, login, can_sign_out, busy, extra_count, env_source) = self
            .source
            .upgrade()
            .map(|source| {
                let win = source.read(cx);
                let auth = &win.menu.github;
                let profile = auth.profile.as_ref();
                let login = profile.map(|p| p.login.clone());
                let env_source = auth.connected() && !auth.can_sign_out();
                let extra = win.menu.github_accounts.len();
                (
                    auth.connected(),
                    login,
                    auth.can_sign_out(),
                    auth.busy(),
                    extra,
                    env_source,
                )
            })
            .unwrap_or((false, None, false, false, 0, false));

        let pill = if busy {
            status_pill(theme, fl!("settings-providers-status-signing-in"), theme.palette[3])
        } else if connected {
            status_pill(theme, fl!("settings-providers-status-connected"), theme.palette[2])
        } else {
            status_pill(theme, fl!("settings-providers-status-not-connected"), theme.muted)
        };

        let summary = match login {
            Some(login) => fl!("settings-providers-github-signed-in", login = login),
            None => fl!("settings-providers-github-not-signed-in"),
        };

        let mut card = ui::SectionCard::new(theme, &fl!("settings-providers-github-section"))
            .debug_selector(|| "settings-providers-github-card".into())
            .child(
                div()
                    .row()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(12.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(theme.foreground))
                            .child(summary),
                    )
                    .child(pill),
            );

        if env_source {
            card = card.child(
                div()
                    .text_size(px(11.))
                    .text_color(rgb(theme.subtext()))
                    .child(fl!("settings-providers-github-env-notice")),
            );
        }

        if extra_count > 0 {
            card = card.child(
                div()
                    .text_size(px(11.))
                    .text_color(rgb(theme.subtext()))
                    .child(fl!(
                        "settings-providers-github-accounts-extra",
                        count = extra_count
                    )),
            );
        }

        let mut buttons: Vec<AnyElement> = Vec::new();
        if !connected {
            buttons.push(
                clickable_button(
                    theme,
                    "providers-github-sign-in",
                    fl!("settings-providers-github-sign-in-browser"),
                    !busy,
                    cx.listener(|this, _, _, cx| {
                        this.providers.github.error = None;
                        if let Some(source) = this.source.upgrade() {
                            source.update(cx, |win, cx| {
                                win.start_github();
                                cx.notify();
                            });
                        }
                        cx.notify();
                    }),
                )
                .into_any_element(),
            );
        }
        buttons.push(
            clickable_button(
                theme,
                "providers-github-open-manager",
                fl!("settings-providers-github-open-manager"),
                true,
                cx.listener(|this, _, _, cx| {
                    if let Some(source) = this.source.upgrade() {
                        source.update(cx, |win, cx| {
                            win.menu.page = Some(crate::menu::Page::GitHub);
                            cx.notify();
                        });
                    }
                }),
            )
            .into_any_element(),
        );
        if can_sign_out {
            buttons.push(
                clickable_button(
                    theme,
                    "providers-github-sign-out",
                    fl!("settings-providers-sign-out"),
                    !busy,
                    cx.listener(|this, _, _, cx| {
                        this.providers.github.error = None;
                        this.providers.github.message = None;
                        if let Some(source) = this.source.upgrade() {
                            source.update(cx, |win, cx| {
                                win.menu.github.sign_out();
                                cx.notify();
                            });
                        }
                        cx.notify();
                    }),
                )
                .into_any_element(),
            );
        }
        card = card.child(action_row(buttons));

        if let Some(input) = &self.providers.github.token_input {
            card = card
                .child(labeled_input(
                    theme,
                    fl!("settings-providers-github-token-label"),
                    Some(fl!("settings-providers-github-token-description")),
                    input.clone(),
                ))
                .child(action_row(vec![
                    clickable_button(
                        theme,
                        "providers-github-save-token",
                        fl!("settings-providers-github-token-save"),
                        !busy,
                        cx.listener(|this, _, _, cx| {
                            this.save_github_token(cx);
                        }),
                    )
                    .into_any_element(),
                ]));
        }

        if let Some(banner) = feedback_banner(
            theme,
            self.providers.github.message.as_deref(),
            self.providers.github.error.as_deref(),
        ) {
            card = card.child(banner);
        }

        div().flex().flex_col().child(card)
    }

    fn save_github_token(&mut self, cx: &mut Context<Self>) {
        let Some(input) = &self.providers.github.token_input else {
            return;
        };
        let raw = input.read(cx).text().trim().to_owned();
        if raw.is_empty() {
            return;
        }
        self.providers.github.error = None;
        self.providers.github.message = None;
        let token = SecretString::from(raw);
        let config = self.config.github.clone();
        if let Some(source) = self.source.upgrade() {
            source.update(cx, |win, cx| {
                win.menu.github.use_token(token, &config);
                cx.notify();
            });
        }
        input.update(cx, |input, cx| input.clear(cx));
        cx.notify();
    }
}
