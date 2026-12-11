//! Signing in to the selected review service: browser OAuth, a pasted API
//! key, testing the connection, and signing out. Each runs off the UI thread
//! and saves the credential under the service's id.
// i18n: migrated

use super::credential_dir;
use crate::{i18n::fl, settings_window::SettingsWindow};
use gpui::{prelude::*, *};
use sheprd_review::{
    Client, Organization, SavedCredential, ServiceConfig, Source, oauth, resolve_fresh, save,
    select_store, validate_token,
};
use std::sync::atomic::Ordering;

/// Binds a fresh credential to the service's API URL and fills its identity
/// from `get_me`, returning the organizations the account can reach. A
/// failed lookup keeps the credential, except a missing permission: such a
/// token can read nothing, so saving it would report a connection that never
/// works.
fn identify(
    service: &ServiceConfig,
    cred: &mut SavedCredential,
) -> sheprd_review::Result<Vec<Organization>> {
    if let Ok(url) = service.resolved_api_url() {
        cred.bind(url);
    }
    let me = Client::from_credential(service, cred).and_then(|mut client| client.get_me());
    let me = match me {
        Ok(me) => me,
        Err(sheprd_review::Error::InsufficientScope) => {
            return Err(sheprd_review::Error::InsufficientScope);
        }
        Err(_) => return Ok(Vec::new()),
    };
    match cred {
        SavedCredential::OAuth { email, tenant, .. } => {
            *email = me.email.or(me.name);
            if tenant.is_none()
                && let Some(first) = me.organizations.first()
            {
                *tenant = Some(first.handle.clone());
            }
        }
        SavedCredential::ApiKey {
            organization,
            label,
            ..
        } => {
            *organization = me.organizations.first().map(|o| o.handle.clone());
            *label = me.email.or(me.name).or_else(|| organization.clone());
        }
    }
    Ok(me.organizations)
}

impl SettingsWindow {
    /// The selected service, cloned for background work, with the page's
    /// state reset for a new action. `None` while another save runs.
    fn begin_review_action(&mut self, cx: &mut Context<Self>) -> Option<ServiceConfig> {
        if self.providers.reviews.saving {
            return None;
        }
        let service = self.selected_review_service()?.clone();
        self.providers.reviews.error = None;
        self.providers.reviews.message = None;
        cx.notify();
        Some(service)
    }

    pub(super) fn start_review_oauth(&mut self, cx: &mut Context<Self>) {
        if self.providers.reviews.oauth_cancel.is_some() {
            return;
        }
        let Some(service) = self.begin_review_action(cx) else {
            return;
        };
        let (flow, cancel) = self.providers.reviews.begin_oauth();
        let store = select_store(self.config.reviews.allow_plaintext_credentials);
        let name = service.display_name().to_owned();
        let id = service.id.clone();
        cx.spawn(async move |this, cx| {
            let fail = |error: String, this: &WeakEntity<Self>, cx: &mut AsyncApp| {
                let _ = this.update(cx, |this, cx| {
                    if this.providers.reviews.finish_oauth(flow) {
                        this.providers.reviews.error = Some(error);
                    }
                    cx.notify();
                });
            };
            let api_url = match service.resolved_api_url() {
                Ok(url) => url,
                Err(error) => return fail(error.to_string(), &this, cx),
            };
            let custom = service.is_custom_server();
            let client_id = service.oauth_client_id.clone();
            let prepared = cx
                .background_executor()
                .spawn(async move { oauth::start(&api_url, custom, client_id.as_deref()) })
                .await;
            let pending = match prepared {
                Ok(pending) => pending,
                Err(error) => return fail(error.to_string(), &this, cx),
            };
            let authorize_url = pending.authorize_url.clone();
            cx.update(|cx| cx.open_url(&authorize_url));

            let done = cx
                .background_executor()
                .spawn(async move {
                    let mut cred = pending.wait_and_exchange(|| cancel.load(Ordering::Relaxed))?;
                    let orgs = identify(&service, &mut cred)?;
                    let dir = credential_dir().map_err(sheprd_review::Error::OAuth)?;
                    save(store, &dir, &service.id, Some(&cred))?;
                    Ok::<_, sheprd_review::Error>((cred, orgs))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                // Another service picked meanwhile owns the page now.
                let current =
                    this.providers.reviews.finish_oauth(flow) && this.shows_review_service(&id);
                match done {
                    // A replaced sign-in that still saved a credential only
                    // refreshes the windows; the page belongs to the new one.
                    Ok(_) if !current => this.refresh_main_reviews(cx),
                    Ok((cred, orgs)) => {
                        let provider = &mut this.providers.reviews;
                        provider.source = Some(Source::OAuth);
                        provider.identity = cred.display_identity().map(str::to_owned);
                        provider.message = Some(fl!(
                            "settings-providers-reviews-test-ok",
                            service = name.clone(),
                            orgs = orgs.len()
                        ));
                        provider.organizations = orgs;
                        this.refresh_main_reviews(cx);
                    }
                    Err(sheprd_review::Error::Cancelled) => {}
                    Err(error) => {
                        if current {
                            this.providers.reviews.error = Some(error.to_string());
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn cancel_review_oauth(&mut self, cx: &mut Context<Self>) {
        self.providers.reviews.cancel_oauth();
        cx.notify();
    }

    pub(super) fn save_review_api_key(&mut self, cx: &mut Context<Self>) {
        let Some(input) = &self.providers.reviews.api_key_input else {
            return;
        };
        let raw = input.read(cx).text().trim().to_owned();
        if raw.is_empty() {
            return;
        }
        let token = match validate_token(&raw) {
            Ok(token) => token,
            Err(error) => {
                self.providers.reviews.error = Some(error.to_string());
                cx.notify();
                return;
            }
        };
        let Some(service) = self.begin_review_action(cx) else {
            return;
        };
        let store = select_store(self.config.reviews.allow_plaintext_credentials);
        let name = service.display_name().to_owned();
        let id = service.id.clone();
        self.providers.reviews.saving = true;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let mut cred = SavedCredential::ApiKey {
                        token,
                        organization: None,
                        label: None,
                        api_url: None,
                    };
                    let orgs = identify(&service, &mut cred)?;
                    let dir = credential_dir().map_err(sheprd_review::Error::OAuth)?;
                    save(store, &dir, &service.id, Some(&cred))?;
                    Ok::<_, sheprd_review::Error>((cred, orgs))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.providers.reviews.saving = false;
                if !this.shows_review_service(&id) {
                    // The credential is saved; the page shows another service.
                    this.refresh_main_reviews(cx);
                    return;
                }
                let provider = &mut this.providers.reviews;
                match result {
                    Ok((cred, orgs)) => {
                        provider.source = Some(Source::ApiKey);
                        provider.identity = cred.display_identity().map(str::to_owned);
                        if !orgs.is_empty() {
                            provider.organizations = orgs;
                        }
                        provider.message = Some(fl!(
                            "settings-providers-reviews-key-saved",
                            service = name.clone()
                        ));
                        if let Some(input) = &provider.api_key_input {
                            input.update(cx, |input, cx| input.clear(cx));
                        }
                        this.refresh_main_reviews(cx);
                    }
                    Err(error) => provider.error = Some(error.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn test_review_connection(&mut self, cx: &mut Context<Self>) {
        if self.providers.reviews.checking {
            return;
        }
        let Some(service) = self.begin_review_action(cx) else {
            return;
        };
        let store = select_store(self.config.reviews.allow_plaintext_credentials);
        let name = service.display_name().to_owned();
        let id = service.id.clone();
        self.providers.reviews.checking = true;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let dir = credential_dir().map_err(sheprd_review::Error::OAuth)?;
                    // Renew an expiring OAuth token first, as the chat rail does.
                    let resolved =
                        resolve_fresh(store, &dir, &service.id, service.is_custom_server())?
                            .ok_or(sheprd_review::Error::NotSignedIn)?;
                    let mut client = Client::from_credential(&service, &resolved.credential)?;
                    let info = client.get_me()?;
                    Ok::<_, sheprd_review::Error>((resolved.source, info))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.providers.reviews.checking = false;
                if !this.shows_review_service(&id) {
                    // The picked service's status check waited on this one.
                    this.refresh_review_status(cx);
                    return;
                }
                let provider = &mut this.providers.reviews;
                match result {
                    Ok((source, info)) => {
                        provider.source = Some(source);
                        provider.identity = info
                            .email
                            .or(info.name)
                            .or_else(|| info.organizations.first().map(|o| o.name.clone()));
                        provider.message = Some(fl!(
                            "settings-providers-reviews-test-ok",
                            service = name.clone(),
                            orgs = info.organizations.len()
                        ));
                        provider.organizations = info.organizations;
                        this.refresh_main_reviews(cx);
                    }
                    Err(error) => provider.error = Some(error.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn sign_out_review_service(&mut self, cx: &mut Context<Self>) {
        let Some(service) = self.begin_review_action(cx) else {
            return;
        };
        let store = select_store(self.config.reviews.allow_plaintext_credentials);
        let name = service.display_name().to_owned();
        let id = service.id.clone();
        self.providers.reviews.saving = true;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let dir = credential_dir().map_err(sheprd_review::Error::OAuth)?;
                    save(store, &dir, &service.id, None)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.providers.reviews.saving = false;
                if !this.shows_review_service(&id) {
                    // The credential is saved; the page shows another service.
                    this.refresh_main_reviews(cx);
                    return;
                }
                let provider = &mut this.providers.reviews;
                match result {
                    Ok(()) => {
                        provider.source = None;
                        provider.identity = None;
                        provider.organizations.clear();
                        provider.message = Some(fl!(
                            "settings-providers-reviews-signed-out",
                            service = name.clone()
                        ));
                        this.refresh_main_reviews(cx);
                    }
                    Err(error) => provider.error = Some(error.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
    }
}
