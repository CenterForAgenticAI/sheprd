//! Drawing the Review services tab: the services list, then the selected
//! service's sign-in and options cards.
// i18n: migrated

use super::{
    super::{action_row, clickable_button, feedback_banner, labeled_input, status_pill},
    kind_label,
};
use crate::{
    direction::Logical,
    i18n::fl,
    settings_window::{SettingsWindow, ui},
};
use gpui::{prelude::*, *};
use sheprd_review::{API_KEYS_URL, ServiceConfig, ServiceKind, Source};

impl SettingsWindow {
    pub(in crate::settings_window) fn render_reviews_provider(
        &self,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = &self.theme;
        if !self.config.features.review_services {
            return div().mt(px(12.)).child(
                ui::card(theme).py(px(12.)).child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(theme.subtext()))
                        .child(fl!("settings-providers-reviews-disabled")),
                ),
            );
        }
        let page = div().flex().flex_col().child(self.render_review_list(cx));
        match self.selected_review_service() {
            Some(service) => page
                .child(self.render_review_auth(service, cx))
                .child(self.render_review_options(service, cx)),
            None => page.children(
                feedback_banner(
                    theme,
                    self.providers.reviews.message.as_deref(),
                    self.providers.reviews.error.as_deref(),
                )
                .map(|banner| div().mt(px(8.)).child(banner)),
            ),
        }
    }

    fn render_review_list(&self, cx: &mut Context<Self>) -> ui::SectionCard {
        let theme = &self.theme;
        let provider = &self.providers.reviews;
        let busy = provider.saving;
        let selected = self.selected_review_service().map(|s| s.id.clone());
        let mut card = ui::SectionCard::new(theme, &fl!("settings-providers-reviews-list-section"))
            .debug_selector(|| "settings-providers-reviews-list".into())
            .child(
                div()
                    .text_size(px(11.))
                    .line_height(px(15.))
                    .text_color(rgb(theme.subtext()))
                    .child(fl!("settings-providers-reviews-list-description")),
            );
        let services = &self.config.reviews.services;
        for (index, service) in services.iter().enumerate() {
            let id = service.id.clone();
            let toggle_id = id.clone();
            let is_selected = selected.as_deref() == Some(service.id.as_str());
            let detail = if service.enabled {
                kind_label(service.kind)
            } else {
                format!(
                    "{} · {}",
                    kind_label(service.kind),
                    fl!("settings-providers-reviews-off")
                )
            };
            let toggle = ui::toggle(
                theme,
                format!("providers-reviews-enabled-{index}"),
                service.enabled,
                !busy,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.toggle_review_service(toggle_id.clone(), cx);
            }));
            let name = div()
                .id(("providers-reviews-select", index))
                .debug_selector(move || format!("providers-reviews-select-{index}"))
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .cursor_pointer()
                .child(
                    div()
                        .text_size(px(12.))
                        .font_weight(if is_selected {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::MEDIUM
                        })
                        .text_color(rgb(if is_selected {
                            theme.primary()
                        } else {
                            theme.foreground
                        }))
                        .truncate()
                        .child(service.display_name().to_owned()),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(rgb(theme.subtext()))
                        .child(detail),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.select_review_service(id.clone(), cx);
                }));
            card = card.child(
                div()
                    .row()
                    .items_center()
                    .gap(px(12.))
                    .py(px(2.))
                    .child(name)
                    .child(toggle),
            );
        }
        let has_greptile = services.iter().any(|s| s.kind == ServiceKind::Greptile);
        let full = services.len() >= sheprd_review::MAX_SERVICES;
        let mut adds: Vec<AnyElement> = Vec::new();
        let presets = [
            (
                ServiceKind::Greptile,
                "greptile",
                fl!("settings-providers-reviews-add-greptile"),
            ),
            (
                ServiceKind::SelfHosted,
                "self-hosted",
                fl!("settings-providers-reviews-add-self-hosted"),
            ),
            (
                ServiceKind::Custom,
                "custom",
                fl!("settings-providers-reviews-add-custom"),
            ),
        ];
        for (kind, key, label) in presets {
            if kind == ServiceKind::Greptile && has_greptile {
                continue;
            }
            adds.push(
                clickable_button(
                    theme,
                    format!("providers-reviews-add-{key}"),
                    label,
                    !busy && !full,
                    cx.listener(move |this, _, _, cx| this.add_review_service(kind, cx)),
                )
                .into_any_element(),
            );
        }
        adds.push(
            clickable_button(
                theme,
                "providers-reviews-build-own",
                fl!("settings-providers-reviews-build-own"),
                true,
                cx.listener(|this, _, _, cx| this.copy_build_review_service_prompt(cx)),
            )
            .into_any_element(),
        );
        card.child(action_row(adds))
    }

    fn render_review_auth(
        &self,
        service: &ServiceConfig,
        cx: &mut Context<Self>,
    ) -> ui::SectionCard {
        let theme = &self.theme;
        let state = &self.providers.reviews;
        let name = service.display_name().to_owned();
        let oauth_busy = state.oauth_cancel.is_some();
        let busy = state.saving || state.checking || oauth_busy;
        let connected = state.source.is_some();
        let (pill_text, pill_color) = if oauth_busy {
            (
                fl!("settings-providers-status-signing-in"),
                theme.palette[3],
            )
        } else if state.saving {
            (fl!("settings-providers-status-saving"), theme.palette[3])
        } else if state.checking {
            (fl!("settings-providers-status-checking"), theme.palette[3])
        } else if connected {
            (fl!("settings-providers-status-connected"), theme.palette[2])
        } else {
            (fl!("settings-providers-status-not-connected"), theme.muted)
        };
        let source_label = match state.source {
            Some(Source::Environment) => Some(fl!("settings-providers-reviews-source-env")),
            Some(Source::ApiKey) => Some(fl!("settings-providers-reviews-source-api-key")),
            Some(Source::OAuth) => Some(fl!("settings-providers-reviews-source-oauth")),
            None => None,
        };
        let summary = match (&state.identity, source_label) {
            (Some(identity), Some(source)) => fl!(
                "settings-providers-reviews-signed-in-as",
                identity = identity.as_str(),
                source = source
            ),
            (None, Some(source)) => fl!("settings-providers-reviews-signed-in", source = source),
            _ => fl!(
                "settings-providers-reviews-not-signed-in",
                service = name.clone()
            ),
        };
        let mut card = ui::SectionCard::new(
            theme,
            &fl!("settings-providers-reviews-section", service = name.clone()),
        )
        .debug_selector(|| "settings-providers-reviews-card".into())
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
                .child(status_pill(theme, pill_text, pill_color)),
        );

        let mut buttons: Vec<AnyElement> = Vec::new();
        buttons.push(if oauth_busy {
            clickable_button(
                theme,
                "providers-reviews-oauth-cancel",
                fl!("settings-providers-reviews-oauth-cancel"),
                true,
                cx.listener(|this, _, _, cx| this.cancel_review_oauth(cx)),
            )
            .into_any_element()
        } else {
            clickable_button(
                theme,
                "providers-reviews-oauth",
                fl!(
                    "settings-providers-reviews-oauth-button",
                    service = name.clone()
                ),
                !busy,
                cx.listener(|this, _, _, cx| this.start_review_oauth(cx)),
            )
            .into_any_element()
        });
        if service.kind == ServiceKind::Greptile {
            buttons.push(
                clickable_button(
                    theme,
                    "providers-reviews-open-keys",
                    fl!("settings-providers-reviews-open-keys"),
                    true,
                    |_, _, cx| cx.open_url(API_KEYS_URL),
                )
                .into_any_element(),
            );
        }
        if connected {
            buttons.push(
                clickable_button(
                    theme,
                    "providers-reviews-test",
                    fl!("settings-providers-reviews-test"),
                    !busy,
                    cx.listener(|this, _, _, cx| this.test_review_connection(cx)),
                )
                .into_any_element(),
            );
            if state.source != Some(Source::Environment) {
                buttons.push(
                    clickable_button(
                        theme,
                        "providers-reviews-sign-out",
                        fl!("settings-providers-sign-out"),
                        !busy,
                        cx.listener(|this, _, _, cx| this.sign_out_review_service(cx)),
                    )
                    .into_any_element(),
                );
            }
        }
        card = card.child(action_row(buttons));

        if let Some(api_key_input) = &state.api_key_input {
            let description = if service.kind == ServiceKind::Greptile {
                fl!("settings-providers-reviews-api-key-description-greptile")
            } else {
                fl!("settings-providers-reviews-api-key-description")
            };
            card = card
                .child(labeled_input(
                    theme,
                    fl!("settings-providers-reviews-api-key-label"),
                    Some(description),
                    api_key_input.clone(),
                ))
                .child(action_row(vec![
                    clickable_button(
                        theme,
                        "providers-reviews-save-key",
                        fl!("settings-providers-reviews-api-key-save"),
                        !busy,
                        cx.listener(|this, _, _, cx| this.save_review_api_key(cx)),
                    )
                    .into_any_element(),
                ]));
        }
        if let Some(banner) =
            feedback_banner(theme, state.message.as_deref(), state.error.as_deref())
        {
            card = card.child(banner);
        }
        card
    }

    fn render_review_options(
        &self,
        service: &ServiceConfig,
        cx: &mut Context<Self>,
    ) -> ui::SectionCard {
        let theme = &self.theme;
        let state = &self.providers.reviews;
        let busy = state.saving || state.checking || state.oauth_cancel.is_some();
        let greptile = service.kind == ServiceKind::Greptile;
        let mut card = ui::SectionCard::new(
            theme,
            &fl!(
                "settings-providers-reviews-settings-section",
                service = service.display_name().to_owned()
            ),
        )
        .debug_selector(|| "settings-providers-reviews-options".into());

        let security_toggle = ui::toggle(
            theme,
            "providers-reviews-security-toggle",
            state.security_findings,
            !busy,
        )
        .on_click(cx.listener(|this, _, _, cx| {
            this.providers.reviews.security_findings = !this.providers.reviews.security_findings;
            this.save_review_options(cx);
        }));
        card = card.child(
            ui::row(
                theme,
                "providers-reviews-security-row",
                fl!("settings-providers-reviews-security-label"),
            )
            .description(fl!("settings-providers-reviews-security-description"))
            .control(security_toggle)
            .last(),
        );
        if let Some(input) = &state.name_input {
            card = card.child(labeled_input(
                theme,
                fl!("settings-providers-reviews-name-label"),
                Some(fl!("settings-providers-reviews-name-description")),
                input.clone(),
            ));
        }
        if let Some(input) = &state.api_url_input {
            let description = if greptile {
                fl!("settings-providers-reviews-api-url-description-greptile")
            } else {
                fl!("settings-providers-reviews-api-url-description")
            };
            card = card.child(labeled_input(
                theme,
                fl!("settings-providers-reviews-api-url-label"),
                Some(description),
                input.clone(),
            ));
        }
        if let Some(input) = &state.tenant_input {
            card = card.child(labeled_input(
                theme,
                fl!("settings-providers-reviews-tenant-label"),
                Some(fl!("settings-providers-reviews-tenant-description")),
                input.clone(),
            ));
        }
        card = card.child(self.render_review_orgs(busy, cx));
        card.child(action_row(vec![
            clickable_button(
                theme,
                "providers-reviews-save-options",
                fl!("settings-providers-save"),
                !busy,
                cx.listener(|this, _, _, cx| this.save_review_options(cx)),
            )
            .into_any_element(),
            clickable_button(
                theme,
                "providers-reviews-refresh",
                fl!("settings-providers-refresh"),
                !busy,
                cx.listener(|this, _, _, cx| this.refresh_review_status(cx)),
            )
            .into_any_element(),
            clickable_button(
                theme,
                "providers-reviews-remove",
                fl!("settings-providers-reviews-remove"),
                !busy,
                cx.listener(|this, _, _, cx| this.remove_review_service(cx)),
            )
            .into_any_element(),
        ]))
    }

    /// The organizations the account reaches, each picking the tenant.
    fn render_review_orgs(&self, busy: bool, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        let state = &self.providers.reviews;
        if state.organizations.is_empty() {
            return div().when(state.source.is_some(), |el| {
                el.text_size(px(11.))
                    .text_color(rgb(theme.subtext()))
                    .child(fl!("settings-providers-reviews-orgs-empty"))
            });
        }
        let mut pills = div().row().flex_wrap().gap(px(6.));
        for (index, org) in state.organizations.iter().enumerate() {
            let handle = org.handle.clone();
            let label = if org.name == org.handle {
                org.handle.clone()
            } else {
                format!("{} ({})", org.name, org.handle)
            };
            pills = pills.child(clickable_button(
                theme,
                format!("providers-reviews-org-{index}"),
                label,
                !busy,
                cx.listener(move |this, _, _, cx| {
                    if let Some(input) = &this.providers.reviews.tenant_input {
                        input.update(cx, |input, cx| input.set_text_selected(&handle, cx));
                    }
                    this.save_review_options(cx);
                }),
            ));
        }
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .text_size(px(11.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(theme.subtext()))
                    .child(fl!("settings-providers-reviews-orgs-label")),
            )
            .child(pills)
    }
}
