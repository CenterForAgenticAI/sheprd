//! GitLab tab inside Settings > Providers: lists saved GitLab instances
//! (`gitlab.com` and self-managed), saves or removes personal access tokens
//! off the UI thread, and opens the OAuth sign-in flow.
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
use sheprd_credentials::Store;
use sheprd_orchestrator::gitlab::saved;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct SavedGitLabHost {
    pub(super) host: String,
    pub(super) oauth: bool,
}

#[derive(Default)]
pub(super) struct GitLabProvider {
    pub(super) hosts: Vec<SavedGitLabHost>,
    host_input: Option<Entity<SearchInput>>,
    token_input: Option<Entity<SearchInput>>,
    loading: bool,
    saving: bool,
    message: Option<String>,
    error: Option<String>,
}

impl GitLabProvider {
    pub(super) fn sync_appearance(&self, config: &Config, theme: &Theme, cx: &mut App) {
        for input in [&self.host_input, &self.token_input].into_iter().flatten() {
            input.update(cx, |input, cx| {
                input.set_appearance(config.ui.clone(), theme.clone(), cx);
            });
        }
    }
}

impl SettingsWindow {
    pub(super) fn open_gitlab_provider(&mut self, cx: &mut Context<Self>) {
        if self.providers.gitlab.host_input.is_none() {
            self.providers.gitlab.host_input = Some(provider_input(
                || fl!("settings-providers-gitlab-host-placeholder"),
                "gitlab.com", // i18n: data
                false,
                &self.config,
                &self.theme,
                cx,
            ));
        }
        if self.providers.gitlab.token_input.is_none() {
            self.providers.gitlab.token_input = Some(provider_input(
                || fl!("settings-providers-gitlab-token-placeholder"),
                "",
                true,
                &self.config,
                &self.theme,
                cx,
            ));
        }
        self.refresh_gitlab_provider(cx);
    }

    fn refresh_gitlab_provider(&mut self, cx: &mut Context<Self>) {
        if self.providers.gitlab.loading || !self.reads_provider_credentials(cx) {
            return;
        }
        let store = Store::for_policy(self.config.gitlab.allow_plaintext_credentials);
        self.providers.gitlab.loading = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let record = saved::read(store)?;
                    let hosts = record
                        .hosts()
                        .map(|host| SavedGitLabHost {
                            host: host.to_owned(),
                            oauth: matches!(record.kept(host), Some(saved::Kept::OAuth(_))),
                        })
                        .collect::<Vec<_>>();
                    Ok::<_, sheprd_orchestrator::gitlab::Error>(hosts)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.providers.gitlab.loading = false;
                match result {
                    Ok(hosts) => this.providers.gitlab.hosts = hosts,
                    Err(error) => this.providers.gitlab.error = Some(error.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn render_gitlab_provider(&self, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let state = &self.providers.gitlab;
        let pill = if state.saving {
            status_pill(
                theme,
                fl!("settings-providers-status-saving"),
                theme.palette[3],
            )
        } else if state.loading {
            status_pill(
                theme,
                fl!("settings-providers-status-checking"),
                theme.palette[3],
            )
        } else if !state.hosts.is_empty() {
            status_pill(
                theme,
                fl!("settings-providers-status-connected"),
                theme.palette[2],
            )
        } else {
            status_pill(
                theme,
                fl!("settings-providers-status-not-connected"),
                theme.muted,
            )
        };

        let mut card = ui::SectionCard::new(theme, &fl!("settings-providers-gitlab-section"))
            .debug_selector(|| "settings-providers-gitlab-card".into())
            .child(
                div()
                    .row()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .child(action_row(vec![
                        clickable_button(
                            theme,
                            "providers-gitlab-open-oauth",
                            fl!("settings-providers-gitlab-open-oauth"),
                            !state.saving,
                            cx.listener(|this, _, window, cx| {
                                if let Some(source) = this.source.upgrade() {
                                    source.update(cx, |win, cx| {
                                        win.open_gitlab_page(window, cx);
                                    });
                                }
                            }),
                        )
                        .into_any_element(),
                    ]))
                    .child(pill),
            );

        if state.hosts.is_empty() {
            card = card.child(
                div()
                    .text_size(px(11.))
                    .text_color(rgb(theme.subtext()))
                    .child(fl!("settings-providers-gitlab-empty")),
            );
        } else {
            let mut list = div().flex().flex_col().gap(px(6.));
            for (index, item) in state.hosts.iter().enumerate() {
                let host = item.host.clone();
                let kind_label = if item.oauth {
                    fl!("settings-providers-gitlab-kind-oauth")
                } else {
                    fl!("settings-providers-gitlab-kind-token")
                };
                list = list.child(
                    div()
                        .row()
                        .items_center()
                        .justify_between()
                        .gap(px(8.))
                        .py(px(4.))
                        .border_b_1()
                        .border_color(rgb(theme.active))
                        .child(
                            div()
                                .row()
                                .items_center()
                                .gap(px(8.))
                                .min_w_0()
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(rgb(theme.foreground))
                                        .child(item.host.clone()),
                                )
                                .child(status_pill(theme, kind_label, theme.palette[4])),
                        )
                        .child(clickable_button(
                            theme,
                            format!("providers-gitlab-remove-{index}"),
                            fl!("settings-providers-remove"),
                            !state.saving,
                            cx.listener(move |this, _, _, cx| {
                                this.remove_gitlab_host(host.clone(), cx);
                            }),
                        )),
                );
            }
            card = card.child(list);
        }

        if let (Some(host_input), Some(token_input)) = (&state.host_input, &state.token_input) {
            card = card
                .child(labeled_input(
                    theme,
                    fl!("settings-providers-gitlab-host-label"),
                    None,
                    host_input.clone(),
                ))
                .child(labeled_input(
                    theme,
                    fl!("settings-providers-gitlab-token-label"),
                    Some(fl!("settings-providers-gitlab-token-description")),
                    token_input.clone(),
                ))
                .child(action_row(vec![
                    clickable_button(
                        theme,
                        "providers-gitlab-save",
                        fl!("settings-providers-save"),
                        !state.saving,
                        cx.listener(|this, _, _, cx| this.save_gitlab_token(cx)),
                    )
                    .into_any_element(),
                ]));
        }

        if let Some(banner) =
            feedback_banner(theme, state.message.as_deref(), state.error.as_deref())
        {
            card = card.child(banner);
        }

        div().flex().flex_col().child(card)
    }

    fn save_gitlab_token(&mut self, cx: &mut Context<Self>) {
        if self.providers.gitlab.saving {
            return;
        }
        let Some(host_input) = &self.providers.gitlab.host_input else {
            return;
        };
        let Some(token_input) = &self.providers.gitlab.token_input else {
            return;
        };
        let host = host_input.read(cx).text().trim().to_owned();
        let raw_token = token_input.read(cx).text().trim().to_owned();
        if host.is_empty() || raw_token.is_empty() {
            return;
        }
        let store = Store::for_policy(self.config.gitlab.allow_plaintext_credentials);
        self.providers.gitlab.saving = true;
        self.providers.gitlab.error = None;
        self.providers.gitlab.message = None;
        cx.notify();
        let token = SecretString::from(raw_token);
        let host_label = host.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    saved::save(store, &host, Some(token))?;
                    let record = saved::read(store)?;
                    Ok::<_, sheprd_orchestrator::gitlab::Error>(
                        record
                            .hosts()
                            .map(|h| SavedGitLabHost {
                                host: h.to_owned(),
                                oauth: matches!(record.kept(h), Some(saved::Kept::OAuth(_))),
                            })
                            .collect::<Vec<_>>(),
                    )
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.providers.gitlab.saving = false;
                match result {
                    Ok(hosts) => {
                        this.providers.gitlab.hosts = hosts;
                        this.providers.gitlab.message =
                            Some(fl!("settings-providers-gitlab-saved", host = host_label));
                        if let Some(input) = &this.providers.gitlab.token_input {
                            input.update(cx, |input, cx| input.clear(cx));
                        }
                        this.notify_provider_credentials_changed(cx);
                    }
                    Err(error) => {
                        this.providers.gitlab.error = Some(error.to_string());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn remove_gitlab_host(&mut self, host: String, cx: &mut Context<Self>) {
        if self.providers.gitlab.saving {
            return;
        }
        let store = Store::for_policy(self.config.gitlab.allow_plaintext_credentials);
        self.providers.gitlab.saving = true;
        self.providers.gitlab.error = None;
        self.providers.gitlab.message = None;
        cx.notify();
        let host_label = host.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    saved::save(store, &host, None)?;
                    let record = saved::read(store)?;
                    Ok::<_, sheprd_orchestrator::gitlab::Error>(
                        record
                            .hosts()
                            .map(|h| SavedGitLabHost {
                                host: h.to_owned(),
                                oauth: matches!(record.kept(h), Some(saved::Kept::OAuth(_))),
                            })
                            .collect::<Vec<_>>(),
                    )
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.providers.gitlab.saving = false;
                match result {
                    Ok(hosts) => {
                        this.providers.gitlab.hosts = hosts;
                        this.providers.gitlab.message =
                            Some(fl!("settings-providers-gitlab-removed", host = host_label));
                        this.notify_provider_credentials_changed(cx);
                    }
                    Err(error) => {
                        this.providers.gitlab.error = Some(error.to_string());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}
