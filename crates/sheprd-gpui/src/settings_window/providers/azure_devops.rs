//! Azure DevOps tab inside Settings > Providers: lists saved organizations and
//! adds or removes per-organization personal access tokens off the UI thread.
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
use sheprd_orchestrator::azure::saved;

#[derive(Default)]
pub(super) struct AzureDevOpsProvider {
    pub(super) organizations: Vec<String>,
    org_input: Option<Entity<SearchInput>>,
    token_input: Option<Entity<SearchInput>>,
    loading: bool,
    saving: bool,
    message: Option<String>,
    error: Option<String>,
}

impl AzureDevOpsProvider {
    pub(super) fn sync_appearance(&self, config: &Config, theme: &Theme, cx: &mut App) {
        for input in [&self.org_input, &self.token_input].into_iter().flatten() {
            input.update(cx, |input, cx| {
                input.set_appearance(config.ui.clone(), theme.clone(), cx);
            });
        }
    }
}

impl SettingsWindow {
    pub(super) fn open_azure_devops_provider(&mut self, cx: &mut Context<Self>) {
        if self.providers.azure_devops.org_input.is_none() {
            self.providers.azure_devops.org_input = Some(provider_input(
                || fl!("settings-providers-azure-org-placeholder"),
                "",
                false,
                &self.config,
                &self.theme,
                cx,
            ));
        }
        if self.providers.azure_devops.token_input.is_none() {
            self.providers.azure_devops.token_input = Some(provider_input(
                || fl!("settings-providers-azure-token-placeholder"),
                "",
                true,
                &self.config,
                &self.theme,
                cx,
            ));
        }
        self.refresh_azure_devops_provider(cx);
    }

    fn refresh_azure_devops_provider(&mut self, cx: &mut Context<Self>) {
        if self.providers.azure_devops.loading || !self.reads_provider_credentials(cx) {
            return;
        }
        let store = Store::for_policy(self.config.azure_devops.allow_plaintext_credentials);
        self.providers.azure_devops.loading = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let record = saved::read(store)?;
                    Ok::<_, sheprd_orchestrator::azure::Error>(
                        record
                            .organizations()
                            .map(str::to_owned)
                            .collect::<Vec<_>>(),
                    )
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.providers.azure_devops.loading = false;
                match result {
                    Ok(orgs) => this.providers.azure_devops.organizations = orgs,
                    Err(error) => this.providers.azure_devops.error = Some(error.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn render_azure_devops_provider(&self, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let state = &self.providers.azure_devops;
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
        } else if !state.organizations.is_empty() {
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

        let mut card = ui::SectionCard::new(theme, &fl!("settings-providers-azure-section"))
            .debug_selector(|| "settings-providers-azure-card".into())
            .child(div().row().items_center().justify_end().child(pill));

        if state.organizations.is_empty() {
            card = card.child(
                div()
                    .text_size(px(11.))
                    .text_color(rgb(theme.subtext()))
                    .child(fl!("settings-providers-azure-empty")),
            );
        } else {
            let mut list = div().flex().flex_col().gap(px(6.));
            for (index, org) in state.organizations.iter().enumerate() {
                let org_name = org.clone();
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
                                .text_size(px(12.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgb(theme.foreground))
                                .child(org.clone()),
                        )
                        .child(clickable_button(
                            theme,
                            format!("providers-azure-remove-{index}"),
                            fl!("settings-providers-remove"),
                            !state.saving,
                            cx.listener(move |this, _, _, cx| {
                                this.remove_azure_devops_org(org_name.clone(), cx);
                            }),
                        )),
                );
            }
            card = card.child(list);
        }

        if let (Some(org_input), Some(token_input)) = (&state.org_input, &state.token_input) {
            card = card
                .child(labeled_input(
                    theme,
                    fl!("settings-providers-azure-org-label"),
                    None,
                    org_input.clone(),
                ))
                .child(labeled_input(
                    theme,
                    fl!("settings-providers-azure-token-label"),
                    Some(fl!("settings-providers-azure-token-description")),
                    token_input.clone(),
                ))
                .child(action_row(vec![
                    clickable_button(
                        theme,
                        "providers-azure-save",
                        fl!("settings-providers-save"),
                        !state.saving,
                        cx.listener(|this, _, _, cx| this.save_azure_devops_token(cx)),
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

    fn save_azure_devops_token(&mut self, cx: &mut Context<Self>) {
        if self.providers.azure_devops.saving {
            return;
        }
        let Some(org_input) = &self.providers.azure_devops.org_input else {
            return;
        };
        let Some(token_input) = &self.providers.azure_devops.token_input else {
            return;
        };
        let org = org_input.read(cx).text().trim().to_owned();
        let raw_token = token_input.read(cx).text().trim().to_owned();
        if org.is_empty() || raw_token.is_empty() {
            return;
        }
        let store = Store::for_policy(self.config.azure_devops.allow_plaintext_credentials);
        self.providers.azure_devops.saving = true;
        self.providers.azure_devops.error = None;
        self.providers.azure_devops.message = None;
        cx.notify();
        let token = SecretString::from(raw_token);
        let org_label = org.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    saved::save(store, &org, Some(token))?;
                    let record = saved::read(store)?;
                    Ok::<_, sheprd_orchestrator::azure::Error>(
                        record
                            .organizations()
                            .map(str::to_owned)
                            .collect::<Vec<_>>(),
                    )
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.providers.azure_devops.saving = false;
                match result {
                    Ok(orgs) => {
                        this.providers.azure_devops.organizations = orgs;
                        this.providers.azure_devops.message =
                            Some(fl!("settings-providers-azure-saved", org = org_label));
                        if let Some(input) = &this.providers.azure_devops.token_input {
                            input.update(cx, |input, cx| input.clear(cx));
                        }
                        this.notify_provider_credentials_changed(cx);
                    }
                    Err(error) => {
                        this.providers.azure_devops.error = Some(error.to_string());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn remove_azure_devops_org(&mut self, org: String, cx: &mut Context<Self>) {
        if self.providers.azure_devops.saving {
            return;
        }
        let store = Store::for_policy(self.config.azure_devops.allow_plaintext_credentials);
        self.providers.azure_devops.saving = true;
        self.providers.azure_devops.error = None;
        self.providers.azure_devops.message = None;
        cx.notify();
        let org_label = org.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    saved::save(store, &org, None)?;
                    let record = saved::read(store)?;
                    Ok::<_, sheprd_orchestrator::azure::Error>(
                        record
                            .organizations()
                            .map(str::to_owned)
                            .collect::<Vec<_>>(),
                    )
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.providers.azure_devops.saving = false;
                match result {
                    Ok(orgs) => {
                        this.providers.azure_devops.organizations = orgs;
                        this.providers.azure_devops.message =
                            Some(fl!("settings-providers-azure-removed", org = org_label));
                        this.notify_provider_credentials_changed(cx);
                    }
                    Err(error) => {
                        this.providers.azure_devops.error = Some(error.to_string());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}
