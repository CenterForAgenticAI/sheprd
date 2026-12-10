//! Greptile tab inside Settings > Providers: native OAuth 2.0 PKCE browser
//! sign-in, organization API key storage via `sheprd-credentials`, self-hosted
//! API URL, organization tenant (`X-Greptile-Tenant`), Greptile Security toggle,
//! and connection verification — all off the UI thread.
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
use sheprd_greptile::{
    API_KEYS_URL, Client, DEFAULT_API_URL, Organization, SavedCredential, Source, oauth, resolve,
    resolve_fresh, save, select_store, validate_token,
};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

#[derive(Default)]
pub(super) struct GreptileProvider {
    source: Option<Source>,
    identity: Option<String>,
    organizations: Vec<Organization>,
    api_key_input: Option<Entity<SearchInput>>,
    api_url_input: Option<Entity<SearchInput>>,
    tenant_input: Option<Entity<SearchInput>>,
    security_findings: bool,
    checking: bool,
    saving: bool,
    oauth_cancel: Option<Arc<AtomicBool>>,
    /// Counts sign-ins started, so one cancelled and still winding down does
    /// not clear the state of the sign-in that replaced it.
    oauth_flow: u64,
    message: Option<String>,
    error: Option<String>,
}

impl GreptileProvider {
    /// Starts a sign-in: its flow number and the flag that cancels it.
    fn begin_oauth(&mut self) -> (u64, Arc<AtomicBool>) {
        let cancel = Arc::new(AtomicBool::new(false));
        self.oauth_cancel = Some(Arc::clone(&cancel));
        self.oauth_flow = self.oauth_flow.wrapping_add(1);
        (self.oauth_flow, cancel)
    }

    fn cancel_oauth(&mut self) {
        if let Some(cancel) = self.oauth_cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
    }

    /// Ends sign-in `flow`, returning whether it is still the page's current
    /// one; a replaced sign-in leaves the newer one's Cancel in place.
    fn finish_oauth(&mut self, flow: u64) -> bool {
        let current = self.oauth_flow == flow;
        if current {
            self.oauth_cancel = None;
        }
        current
    }

    pub(super) fn sync_appearance(&self, config: &Config, theme: &Theme, cx: &mut App) {
        for input in [&self.api_key_input, &self.api_url_input, &self.tenant_input]
            .into_iter()
            .flatten()
        {
            input.update(cx, |input, cx| {
                input.set_appearance(config.ui.clone(), theme.clone(), cx);
            });
        }
    }
}

fn greptile_credential_dir() -> Result<PathBuf, String> {
    sheprd_client::config_migration::prepare_credential_dir(Some("greptile-credentials"))
        .map_err(|e| e.to_string())
}

impl SettingsWindow {
    pub(super) fn open_greptile_provider(&mut self, cx: &mut Context<Self>) {
        self.providers.greptile.security_findings = self.config.greptile.security_findings;
        if self.providers.greptile.api_key_input.is_none() {
            self.providers.greptile.api_key_input = Some(provider_input(
                || fl!("settings-providers-greptile-api-key-placeholder"),
                "",
                true,
                &self.config,
                &self.theme,
                cx,
            ));
        }
        if self.providers.greptile.api_url_input.is_none() {
            let current = self.config.greptile.api_url.as_deref().unwrap_or("");
            self.providers.greptile.api_url_input = Some(provider_input(
                || DEFAULT_API_URL.to_owned(), // i18n: data
                current,
                false,
                &self.config,
                &self.theme,
                cx,
            ));
        }
        if self.providers.greptile.tenant_input.is_none() {
            let current = self.config.greptile.tenant.as_deref().unwrap_or("");
            self.providers.greptile.tenant_input = Some(provider_input(
                || fl!("settings-providers-greptile-tenant-placeholder"),
                current,
                false,
                &self.config,
                &self.theme,
                cx,
            ));
        }
        self.refresh_greptile_status(cx);
    }

    pub(super) fn greptile_config_changed(&mut self, cx: &mut Context<Self>) {
        self.providers.greptile.security_findings = self.config.greptile.security_findings;
        if let Some(input) = &self.providers.greptile.api_url_input {
            let next = self.config.greptile.api_url.as_deref().unwrap_or("");
            input.update(cx, |input, cx| {
                if next.is_empty() {
                    input.clear(cx);
                } else {
                    input.set_text_selected(next, cx);
                }
            });
        }
        if let Some(input) = &self.providers.greptile.tenant_input {
            let next = self.config.greptile.tenant.as_deref().unwrap_or("");
            input.update(cx, |input, cx| {
                if next.is_empty() {
                    input.clear(cx);
                } else {
                    input.set_text_selected(next, cx);
                }
            });
        }
    }

    fn refresh_greptile_status(&mut self, cx: &mut Context<Self>) {
        if self.providers.greptile.checking || !self.reads_provider_credentials(cx) {
            return;
        }
        let store = select_store(self.config.greptile.allow_plaintext_credentials);
        self.providers.greptile.checking = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let dir = greptile_credential_dir()?;
                    resolve(store, &dir).map_err(|e| e.to_string())
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.providers.greptile.checking = false;
                match result {
                    Ok(Some(resolved)) => {
                        this.providers.greptile.source = Some(resolved.source);
                        this.providers.greptile.identity =
                            resolved.credential.display_identity().map(str::to_owned);
                    }
                    Ok(None) => {
                        this.providers.greptile.source = None;
                        this.providers.greptile.identity = None;
                    }
                    Err(error) => {
                        this.providers.greptile.error = Some(error);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn render_greptile_provider(&self, cx: &mut Context<Self>) -> Div {
        let theme = &self.theme;
        if !self.config.features.greptile {
            return div().mt(px(12.)).child(
                ui::card(theme).py(px(12.)).child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(theme.subtext()))
                        .child(fl!("settings-providers-greptile-disabled")),
                ),
            );
        }

        let state = &self.providers.greptile;
        let oauth_busy = state.oauth_cancel.is_some();
        let busy = state.saving || state.checking || oauth_busy;
        let connected = state.source.is_some();

        let pill = if oauth_busy {
            status_pill(
                theme,
                fl!("settings-providers-status-signing-in"),
                theme.palette[3],
            )
        } else if state.saving {
            status_pill(
                theme,
                fl!("settings-providers-status-saving"),
                theme.palette[3],
            )
        } else if state.checking {
            status_pill(
                theme,
                fl!("settings-providers-status-checking"),
                theme.palette[3],
            )
        } else if connected {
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

        let source_label = match state.source {
            Some(Source::Environment) => Some(fl!("settings-providers-greptile-source-env")),
            Some(Source::ApiKey) => Some(fl!("settings-providers-greptile-source-api-key")),
            Some(Source::OAuth) => Some(fl!("settings-providers-greptile-source-oauth")),
            None => None,
        };
        let summary = match (&state.identity, source_label) {
            (Some(identity), Some(source)) => fl!(
                "settings-providers-greptile-signed-in-as",
                identity = identity.as_str(),
                source = source
            ),
            (None, Some(source)) => fl!("settings-providers-greptile-signed-in", source = source),
            _ => fl!("settings-providers-greptile-not-signed-in"),
        };

        let mut auth_card =
            ui::SectionCard::new(theme, &fl!("settings-providers-greptile-section"))
                .debug_selector(|| "settings-providers-greptile-card".into())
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

        let mut auth_buttons: Vec<AnyElement> = Vec::new();
        if oauth_busy {
            auth_buttons.push(
                clickable_button(
                    theme,
                    "providers-greptile-oauth-cancel",
                    fl!("settings-providers-greptile-oauth-cancel"),
                    true,
                    cx.listener(|this, _, _, cx| this.cancel_greptile_oauth(cx)),
                )
                .into_any_element(),
            );
        } else {
            auth_buttons.push(
                clickable_button(
                    theme,
                    "providers-greptile-oauth",
                    fl!("settings-providers-greptile-oauth-button"),
                    !busy,
                    cx.listener(|this, _, _, cx| this.start_greptile_oauth(cx)),
                )
                .into_any_element(),
            );
        }
        auth_buttons.push(
            clickable_button(
                theme,
                "providers-greptile-open-keys",
                fl!("settings-providers-greptile-open-keys"),
                true,
                |_, _, cx| cx.open_url(API_KEYS_URL),
            )
            .into_any_element(),
        );
        if connected {
            auth_buttons.push(
                clickable_button(
                    theme,
                    "providers-greptile-test",
                    fl!("settings-providers-greptile-test"),
                    !busy,
                    cx.listener(|this, _, _, cx| this.test_greptile_connection(cx)),
                )
                .into_any_element(),
            );
            if state.source != Some(Source::Environment) {
                auth_buttons.push(
                    clickable_button(
                        theme,
                        "providers-greptile-sign-out",
                        fl!("settings-providers-sign-out"),
                        !busy,
                        cx.listener(|this, _, _, cx| this.sign_out_greptile(cx)),
                    )
                    .into_any_element(),
                );
            }
        }
        auth_card = auth_card.child(action_row(auth_buttons));

        if let Some(api_key_input) = &state.api_key_input {
            auth_card = auth_card
                .child(labeled_input(
                    theme,
                    fl!("settings-providers-greptile-api-key-label"),
                    Some(fl!("settings-providers-greptile-api-key-description")),
                    api_key_input.clone(),
                ))
                .child(action_row(vec![
                    clickable_button(
                        theme,
                        "providers-greptile-save-key",
                        fl!("settings-providers-greptile-api-key-save"),
                        !busy,
                        cx.listener(|this, _, _, cx| this.save_greptile_api_key(cx)),
                    )
                    .into_any_element(),
                ]));
        }

        if let Some(banner) =
            feedback_banner(theme, state.message.as_deref(), state.error.as_deref())
        {
            auth_card = auth_card.child(banner);
        }

        // Second card: API URL, tenant selection, Greptile Security toggle.
        let mut options_card =
            ui::SectionCard::new(theme, &fl!("settings-providers-greptile-settings-section"))
                .debug_selector(|| "settings-providers-greptile-options".into());

        let security_on = state.security_findings;
        let security_toggle = ui::toggle(
            theme,
            "providers-greptile-security-toggle",
            security_on,
            !busy,
        )
        .on_click(cx.listener(|this, _, _, cx| {
            this.providers.greptile.security_findings = !this.providers.greptile.security_findings;
            this.save_greptile_options(cx);
        }));
        options_card = options_card.child(
            ui::row(
                theme,
                "providers-greptile-security-row",
                fl!("settings-providers-greptile-security-label"),
            )
            .description(fl!("settings-providers-greptile-security-description"))
            .control(security_toggle)
            .last(),
        );

        if let Some(api_url_input) = &state.api_url_input {
            options_card = options_card.child(labeled_input(
                theme,
                fl!("settings-providers-greptile-api-url-label"),
                Some(fl!("settings-providers-greptile-api-url-description")),
                api_url_input.clone(),
            ));
        }

        if let Some(tenant_input) = &state.tenant_input {
            options_card = options_card.child(labeled_input(
                theme,
                fl!("settings-providers-greptile-tenant-label"),
                Some(fl!("settings-providers-greptile-tenant-description")),
                tenant_input.clone(),
            ));
        }

        if !state.organizations.is_empty() {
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
                    format!("providers-greptile-org-{index}"),
                    label,
                    !busy,
                    cx.listener(move |this, _, _, cx| {
                        if let Some(input) = &this.providers.greptile.tenant_input {
                            input.update(cx, |input, cx| input.set_text_selected(&handle, cx));
                        }
                        this.save_greptile_options(cx);
                    }),
                ));
            }
            options_card = options_card.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(
                        div()
                            .text_size(px(11.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(theme.subtext()))
                            .child(fl!("settings-providers-greptile-orgs-label")),
                    )
                    .child(pills),
            );
        } else if connected {
            options_card = options_card.child(
                div()
                    .text_size(px(11.))
                    .text_color(rgb(theme.subtext()))
                    .child(fl!("settings-providers-greptile-orgs-empty")),
            );
        }

        options_card = options_card.child(action_row(vec![
            clickable_button(
                theme,
                "providers-greptile-save-options",
                fl!("settings-providers-save"),
                !busy,
                cx.listener(|this, _, _, cx| this.save_greptile_options(cx)),
            )
            .into_any_element(),
            clickable_button(
                theme,
                "providers-greptile-refresh",
                fl!("settings-providers-refresh"),
                !busy,
                cx.listener(|this, _, _, cx| this.refresh_greptile_status(cx)),
            )
            .into_any_element(),
        ]));

        div().flex().flex_col().child(auth_card).child(options_card)
    }

    fn start_greptile_oauth(&mut self, cx: &mut Context<Self>) {
        if self.providers.greptile.oauth_cancel.is_some() {
            return;
        }
        let (flow, cancel) = self.providers.greptile.begin_oauth();
        self.providers.greptile.error = None;
        self.providers.greptile.message = None;
        cx.notify();

        let greptile_cfg = self.config.greptile.clone();
        let store = select_store(greptile_cfg.allow_plaintext_credentials);
        cx.spawn(async move |this, cx| {
            let api_url = match greptile_cfg.resolved_api_url() {
                Ok(url) => url,
                Err(error) => {
                    let _ = this.update(cx, |this, cx| {
                        if this.providers.greptile.finish_oauth(flow) {
                            this.providers.greptile.error = Some(error.to_string());
                        }
                        cx.notify();
                    });
                    return;
                }
            };
            let custom = greptile_cfg.is_custom_server();
            let client_id = greptile_cfg.oauth_client_id.clone();
            let prepared = cx
                .background_executor()
                .spawn(async move { oauth::start(&api_url, custom, client_id.as_deref()) })
                .await;
            let pending = match prepared {
                Ok(pending) => pending,
                Err(error) => {
                    let _ = this.update(cx, |this, cx| {
                        if this.providers.greptile.finish_oauth(flow) {
                            this.providers.greptile.error = Some(error.to_string());
                        }
                        cx.notify();
                    });
                    return;
                }
            };
            let authorize_url = pending.authorize_url.clone();
            cx.update(|cx| cx.open_url(&authorize_url));

            let done = cx
                .background_executor()
                .spawn(async move {
                    let mut cred = pending.wait_and_exchange(|| cancel.load(Ordering::Relaxed))?;
                    let mut orgs = Vec::new();
                    let me = Client::from_credential(&greptile_cfg, &cred)
                        .and_then(|mut client| client.get_me());
                    // A token without the needed scopes can read nothing:
                    // saving it would report a connection that never works.
                    if matches!(me, Err(sheprd_greptile::Error::InsufficientScope)) {
                        return Err(sheprd_greptile::Error::InsufficientScope);
                    }
                    if let Ok(me) = me {
                        if let SavedCredential::OAuth { email, tenant, .. } = &mut cred {
                            *email = me.email.or(me.name);
                            if tenant.is_none()
                                && let Some(first) = me.organizations.first()
                            {
                                *tenant = Some(first.handle.clone());
                            }
                        }
                        orgs = me.organizations;
                    }
                    let dir = greptile_credential_dir().map_err(sheprd_greptile::Error::OAuth)?;
                    save(store, &dir, Some(&cred))?;
                    Ok::<_, sheprd_greptile::Error>((cred, orgs))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let current = this.providers.greptile.finish_oauth(flow);
                match done {
                    // A replaced sign-in that still saved a credential only
                    // refreshes the windows; the page belongs to the new one.
                    Ok(_) if !current => this.refresh_main_greptile(cx),
                    Ok((cred, orgs)) => {
                        this.providers.greptile.source = Some(Source::OAuth);
                        this.providers.greptile.identity =
                            cred.display_identity().map(str::to_owned);
                        this.providers.greptile.organizations = orgs;
                        this.providers.greptile.message = Some(fl!(
                            "settings-providers-greptile-test-ok",
                            orgs = this.providers.greptile.organizations.len()
                        ));
                        this.refresh_main_greptile(cx);
                    }
                    Err(sheprd_greptile::Error::Cancelled) => {}
                    Err(error) => {
                        if current {
                            this.providers.greptile.error = Some(error.to_string());
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn cancel_greptile_oauth(&mut self, cx: &mut Context<Self>) {
        self.providers.greptile.cancel_oauth();
        cx.notify();
    }

    fn save_greptile_api_key(&mut self, cx: &mut Context<Self>) {
        if self.providers.greptile.saving {
            return;
        }
        let Some(input) = &self.providers.greptile.api_key_input else {
            return;
        };
        let raw = input.read(cx).text().trim().to_owned();
        if raw.is_empty() {
            return;
        }
        let token = match validate_token(&raw) {
            Ok(token) => token,
            Err(error) => {
                self.providers.greptile.error = Some(error.to_string());
                cx.notify();
                return;
            }
        };
        let greptile_cfg = self.config.greptile.clone();
        let store = select_store(greptile_cfg.allow_plaintext_credentials);
        self.providers.greptile.saving = true;
        self.providers.greptile.error = None;
        self.providers.greptile.message = None;
        cx.notify();

        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let mut cred = SavedCredential::ApiKey {
                        token,
                        organization: None,
                        label: None,
                    };
                    let mut orgs = Vec::new();
                    if let Ok(mut client) = Client::from_credential(&greptile_cfg, &cred)
                        && let Ok(me) = client.get_me()
                    {
                        if let SavedCredential::ApiKey {
                            organization,
                            label,
                            ..
                        } = &mut cred
                        {
                            *organization = me.organizations.first().map(|o| o.handle.clone());
                            *label = me.email.or(me.name).or_else(|| organization.clone());
                        }
                        orgs = me.organizations;
                    }
                    let dir = greptile_credential_dir().map_err(sheprd_greptile::Error::OAuth)?;
                    save(store, &dir, Some(&cred))?;
                    Ok::<_, sheprd_greptile::Error>((cred, orgs))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.providers.greptile.saving = false;
                match result {
                    Ok((cred, orgs)) => {
                        this.providers.greptile.source = Some(Source::ApiKey);
                        this.providers.greptile.identity =
                            cred.display_identity().map(str::to_owned);
                        if !orgs.is_empty() {
                            this.providers.greptile.organizations = orgs;
                        }
                        this.providers.greptile.message =
                            Some(fl!("settings-providers-greptile-key-saved"));
                        if let Some(input) = &this.providers.greptile.api_key_input {
                            input.update(cx, |input, cx| input.clear(cx));
                        }
                        this.refresh_main_greptile(cx);
                    }
                    Err(error) => {
                        this.providers.greptile.error = Some(error.to_string());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn test_greptile_connection(&mut self, cx: &mut Context<Self>) {
        if self.providers.greptile.checking {
            return;
        }
        let greptile_cfg = self.config.greptile.clone();
        let store = select_store(greptile_cfg.allow_plaintext_credentials);
        self.providers.greptile.checking = true;
        self.providers.greptile.error = None;
        self.providers.greptile.message = None;
        cx.notify();

        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let dir = greptile_credential_dir().map_err(sheprd_greptile::Error::OAuth)?;
                    // Renew an expiring OAuth token first, as the chat rail does.
                    let resolved = resolve_fresh(store, &dir, greptile_cfg.is_custom_server())?
                        .ok_or(sheprd_greptile::Error::NotSignedIn)?;
                    let mut client = Client::from_credential(&greptile_cfg, &resolved.credential)?;
                    let info = client.get_me()?;
                    Ok::<_, sheprd_greptile::Error>((resolved.source, info))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.providers.greptile.checking = false;
                match result {
                    Ok((source, info)) => {
                        this.providers.greptile.source = Some(source);
                        this.providers.greptile.identity = info
                            .email
                            .or(info.name)
                            .or_else(|| info.organizations.first().map(|o| o.name.clone()));
                        let org_count = info.organizations.len();
                        this.providers.greptile.organizations = info.organizations;
                        this.providers.greptile.message =
                            Some(fl!("settings-providers-greptile-test-ok", orgs = org_count));
                        this.refresh_main_greptile(cx);
                    }
                    Err(error) => {
                        this.providers.greptile.error = Some(error.to_string());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn sign_out_greptile(&mut self, cx: &mut Context<Self>) {
        if self.providers.greptile.saving {
            return;
        }
        let store = select_store(self.config.greptile.allow_plaintext_credentials);
        self.providers.greptile.saving = true;
        self.providers.greptile.error = None;
        self.providers.greptile.message = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let dir = greptile_credential_dir().map_err(sheprd_greptile::Error::OAuth)?;
                    save(store, &dir, None)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.providers.greptile.saving = false;
                match result {
                    Ok(()) => {
                        this.providers.greptile.source = None;
                        this.providers.greptile.identity = None;
                        this.providers.greptile.organizations.clear();
                        this.providers.greptile.message =
                            Some(fl!("settings-providers-greptile-signed-out"));
                        this.refresh_main_greptile(cx);
                    }
                    Err(error) => {
                        this.providers.greptile.error = Some(error.to_string());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn save_greptile_options(&mut self, cx: &mut Context<Self>) {
        if self.providers.greptile.saving {
            return;
        }
        let api_url = self
            .providers
            .greptile
            .api_url_input
            .as_ref()
            .map(|i| i.read(cx).text().trim().to_owned())
            .filter(|s| !s.is_empty());
        let tenant = self
            .providers
            .greptile
            .tenant_input
            .as_ref()
            .map(|i| i.read(cx).text().trim().to_owned())
            .filter(|s| !s.is_empty());
        let security_findings = self.providers.greptile.security_findings;

        self.providers.greptile.saving = true;
        self.providers.greptile.error = None;
        self.providers.greptile.message = None;
        cx.notify();

        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    Config::save_greptile(api_url.as_deref(), tenant.as_deref(), security_findings)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.providers.greptile.saving = false;
                match result {
                    Ok(()) => {
                        this.providers.greptile.message =
                            Some(fl!("settings-providers-greptile-saved"));
                        this.reload(cx);
                        this.refresh_main_greptile(cx);
                    }
                    Err(error) => {
                        this.providers.greptile.error = Some(error.to_string());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Every main window checks the changed sign-in again, not only the
    /// one that opened Settings. Deferred so it runs outside this update.
    fn refresh_main_greptile(&self, cx: &mut Context<Self>) {
        cx.defer(crate::SheprdWindow::greptile_invalidate_all);
    }
}

#[cfg(test)]
mod tests {
    use super::GreptileProvider;
    use std::sync::atomic::Ordering;

    #[test]
    fn cancelled_sign_in_finishing_late_keeps_the_new_sign_in() {
        let mut provider = GreptileProvider::default();
        let (old, old_cancel) = provider.begin_oauth();
        provider.cancel_oauth();
        assert!(old_cancel.load(Ordering::Relaxed));
        assert!(provider.oauth_cancel.is_none());

        let (new, _) = provider.begin_oauth();
        assert!(!provider.finish_oauth(old));
        assert!(
            provider.oauth_cancel.is_some(),
            "the new sign-in keeps Cancel"
        );
        assert!(provider.finish_oauth(new));
        assert!(provider.oauth_cancel.is_none());
    }
}
