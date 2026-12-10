//! Review services tab inside Settings > Providers: the list of services
//! whose findings the chat's right pane shows (Greptile, a self-hosted
//! reviewer, or any server built with the `sheprd-review-services` skill),
//! and the selected one's sign-in (OAuth 2.0 PKCE or API key), API URL,
//! organization tenant, and security toggle. Network and keyring work runs
//! off the UI thread.
// i18n: migrated

mod auth;
mod edit;
mod view;

use super::provider_input;
use crate::{
    config::{Config, Theme},
    i18n::fl,
    search_input::SearchInput,
    settings_window::SettingsWindow,
};
use gpui::{prelude::*, *};
use sheprd_review::{
    DEFAULT_API_URL, Organization, ServiceConfig, ServiceKind, Source, resolve, select_store,
};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

#[derive(Default)]
pub(super) struct ReviewsProvider {
    /// Id of the service the editor shows; `None` shows the first.
    selected: Option<String>,
    source: Option<Source>,
    identity: Option<String>,
    organizations: Vec<Organization>,
    name_input: Option<Entity<SearchInput>>,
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

impl ReviewsProvider {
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

    /// Forgets what the editor showed for the previous service, including
    /// a pasted key, which must never be saved to, or sent to, another one.
    fn reset_status(&mut self, cx: &mut App) {
        if let Some(input) = &self.api_key_input {
            input.update(cx, |input, cx| input.clear(cx));
        }
        self.cancel_oauth();
        self.source = None;
        self.identity = None;
        self.organizations.clear();
        self.message = None;
        self.error = None;
    }

    pub(super) fn sync_appearance(&self, config: &Config, theme: &Theme, cx: &mut App) {
        for input in [
            &self.name_input,
            &self.api_key_input,
            &self.api_url_input,
            &self.tenant_input,
        ]
        .into_iter()
        .flatten()
        {
            input.update(cx, |input, cx| {
                input.set_appearance(config.ui.clone(), theme.clone(), cx);
            });
        }
    }
}

/// One of the editor's text fields.
type InputField = fn(&mut ReviewsProvider) -> &mut Option<Entity<SearchInput>>;

fn credential_dir() -> Result<PathBuf, String> {
    crate::reviews::credential_dir()
        .ok_or_else(|| fl!("settings-providers-reviews-no-credential-dir"))
}

fn kind_label(kind: ServiceKind) -> String {
    match kind {
        ServiceKind::Greptile => fl!("settings-providers-reviews-kind-greptile"),
        ServiceKind::SelfHosted => fl!("settings-providers-reviews-kind-self-hosted"),
        ServiceKind::Custom => fl!("settings-providers-reviews-kind-custom"),
    }
}

fn set_input(input: &Option<Entity<SearchInput>>, text: &str, cx: &mut App) {
    if let Some(input) = input {
        input.update(cx, |input, cx| {
            if text.is_empty() {
                input.clear(cx);
            } else {
                input.set_text_selected(text, cx);
            }
        });
    }
}

impl SettingsWindow {
    /// Whether the editor still shows service `id`, so a result that
    /// arrives after another was picked does not land on it.
    fn shows_review_service(&self, id: &str) -> bool {
        self.providers.reviews.selected.as_deref() == Some(id)
    }

    /// The service the editor shows.
    fn selected_review_service(&self) -> Option<&ServiceConfig> {
        let services = &self.config.reviews.services;
        match self.providers.reviews.selected.as_deref() {
            // A service just added is picked before the settings that hold
            // it finish loading: show nothing until they do, rather than
            // falling back to another one.
            Some(id) => services.iter().find(|s| s.id == id),
            None => services.first(),
        }
    }

    pub(super) fn open_reviews_provider(&mut self, cx: &mut Context<Self>) {
        // Placeholders are read when drawn, so they follow the language.
        self.ensure_review_input(|p| &mut p.name_input, String::new, false, cx);
        self.ensure_review_input(
            |p| &mut p.api_key_input,
            || fl!("settings-providers-reviews-api-key-placeholder"),
            true,
            cx,
        );
        self.ensure_review_input(
            |p| &mut p.api_url_input,
            || DEFAULT_API_URL.to_owned(), // i18n: data
            false,
            cx,
        );
        self.ensure_review_input(
            |p| &mut p.tenant_input,
            || fl!("settings-providers-reviews-tenant-placeholder"),
            false,
            cx,
        );
        self.reviews_config_changed(cx);
        self.refresh_review_status(cx);
    }

    /// Creates the editor's `field` once, masking what is typed when `masked`.
    fn ensure_review_input(
        &mut self,
        field: InputField,
        hint: fn() -> String,
        masked: bool,
        cx: &mut Context<Self>,
    ) {
        if field(&mut self.providers.reviews).is_none() {
            let input = provider_input(hint, "", masked, &self.config, &self.theme, cx);
            *field(&mut self.providers.reviews) = Some(input);
        }
    }

    /// Refills the editor from the saved settings of the selected service.
    pub(super) fn reviews_config_changed(&mut self, cx: &mut Context<Self>) {
        let Some(service) = self.selected_review_service().cloned() else {
            return;
        };
        let provider = &mut self.providers.reviews;
        if provider.selected.as_deref() != Some(service.id.as_str()) {
            provider.reset_status(cx);
        }
        provider.selected = Some(service.id.clone());
        provider.security_findings = service.security_findings;
        set_input(&provider.name_input, service.name.trim(), cx);
        set_input(
            &provider.api_url_input,
            service.api_url.as_deref().unwrap_or(""),
            cx,
        );
        set_input(
            &provider.tenant_input,
            service.tenant.as_deref().unwrap_or(""),
            cx,
        );
        if let Some(input) = &provider.api_url_input {
            let hint = match service.kind {
                ServiceKind::Greptile => DEFAULT_API_URL,
                _ => "https://reviewer.example.com", // i18n: data
            };
            input.update(cx, |input, cx| {
                input.set_placeholder_with(move || hint.to_owned(), cx);
            });
        }
    }

    /// Shows service `id` in the editor.
    fn select_review_service(&mut self, id: String, cx: &mut Context<Self>) {
        if self.providers.reviews.selected.as_deref() == Some(id.as_str()) {
            return;
        }
        self.providers.reviews.selected = Some(id);
        self.providers.reviews.reset_status(cx);
        self.reviews_config_changed(cx);
        self.refresh_review_status(cx);
        cx.notify();
    }

    fn refresh_review_status(&mut self, cx: &mut Context<Self>) {
        if self.providers.reviews.checking || !self.reads_provider_credentials(cx) {
            return;
        }
        let Some(id) = self.selected_review_service().map(|s| s.id.clone()) else {
            return;
        };
        let store = select_store(self.config.reviews.allow_plaintext_credentials);
        self.providers.reviews.checking = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let lookup = id.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    let dir = credential_dir()?;
                    resolve(store, &dir, &lookup).map_err(|e| e.to_string())
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let provider = &mut this.providers.reviews;
                provider.checking = false;
                // Another service was picked meanwhile: its check could not
                // start while this one ran, so start it now.
                if provider.selected.as_deref() != Some(id.as_str()) {
                    this.refresh_review_status(cx);
                    return;
                }
                match result {
                    Ok(resolved) => {
                        provider.source = resolved.as_ref().map(|r| r.source);
                        provider.identity = resolved
                            .and_then(|r| r.credential.display_identity().map(str::to_owned));
                    }
                    Err(error) => provider.error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Every main window checks the changed services again, not only the
    /// one that opened Settings. Deferred so it runs outside this update.
    fn refresh_main_reviews(&self, cx: &mut Context<Self>) {
        cx.defer(crate::SheprdWindow::reviews_invalidate_all);
    }
}

#[cfg(test)]
mod tests {
    use super::ReviewsProvider;
    use std::sync::atomic::Ordering;

    #[test]
    fn cancelled_sign_in_finishing_late_keeps_the_new_sign_in() {
        let mut provider = ReviewsProvider::default();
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
