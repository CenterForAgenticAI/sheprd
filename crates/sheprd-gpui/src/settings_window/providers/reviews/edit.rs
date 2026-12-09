//! Changing the review services list: adding, removing, turning one on or
//! off, and saving the selected one's options. Each save writes the whole
//! `[reviews]` table off the UI thread, then reloads Settings and tells every
//! window to read the services again.
// i18n: migrated

use super::credential_dir;
use crate::{config::Config, i18n::fl, settings_window::SettingsWindow};
use gpui::{prelude::*, *};
use sheprd_review::{ReviewsConfig, ServiceConfig, ServiceKind, save, select_store};

impl SettingsWindow {
    /// The editor's fields applied to the selected service.
    fn edited_review_service(&self, cx: &App) -> Option<ServiceConfig> {
        let provider = &self.providers.reviews;
        let text = |input: &Option<Entity<crate::search_input::SearchInput>>| {
            input
                .as_ref()
                .map(|i| i.read(cx).text().trim().to_owned())
                .filter(|s| !s.is_empty())
        };
        let mut service = self.selected_review_service()?.clone();
        service.name = text(&provider.name_input).unwrap_or_default();
        service.api_url = text(&provider.api_url_input);
        service.tenant = text(&provider.tenant_input);
        service.security_findings = provider.security_findings;
        Some(service)
    }

    /// Saves `reviews`, then shows `message` and selects `select`.
    fn save_review_services(
        &mut self,
        reviews: ReviewsConfig,
        select: Option<String>,
        message: String,
        cx: &mut Context<Self>,
    ) {
        if self.providers.reviews.saving {
            return;
        }
        if let Err(error) = reviews.check() {
            self.providers.reviews.error = Some(error.to_string());
            cx.notify();
            return;
        }
        self.providers.reviews.saving = true;
        self.providers.reviews.error = None;
        self.providers.reviews.message = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { Config::save_reviews(&reviews) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.providers.reviews.saving = false;
                match result {
                    Ok(()) => {
                        this.reload(cx);
                        if let Some(id) = select {
                            this.select_review_service(id, cx);
                        }
                        this.reviews_config_changed(cx);
                        this.providers.reviews.message = Some(message);
                        this.refresh_main_reviews(cx);
                    }
                    Err(error) => this.providers.reviews.error = Some(error.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn save_review_options(&mut self, cx: &mut Context<Self>) {
        let Some(service) = self.edited_review_service(cx) else {
            return;
        };
        let message = fl!(
            "settings-providers-reviews-saved",
            service = service.display_name().to_owned()
        );
        let mut reviews = self.config.reviews.clone();
        if let Some(slot) = reviews.services.iter_mut().find(|s| s.id == service.id) {
            *slot = service;
        }
        self.save_review_services(reviews, None, message, cx);
    }

    /// Turns service `id` on or off, keeping the editor's unsaved fields
    /// when it is the selected one (turning on needs its URL).
    pub(super) fn toggle_review_service(&mut self, id: String, cx: &mut Context<Self>) {
        let edited = self
            .edited_review_service(cx)
            .filter(|service| service.id == id);
        let mut reviews = self.config.reviews.clone();
        let Some(slot) = reviews.services.iter_mut().find(|s| s.id == id) else {
            return;
        };
        if let Some(edited) = edited {
            *slot = edited;
        }
        slot.enabled = !slot.enabled;
        let message = fl!(
            "settings-providers-reviews-saved",
            service = slot.display_name().to_owned()
        );
        self.save_review_services(reviews, Some(id), message, cx);
    }

    /// Adds a service of `kind`, off until it has a URL (Greptile has one),
    /// and selects it.
    pub(super) fn add_review_service(&mut self, kind: ServiceKind, cx: &mut Context<Self>) {
        let mut reviews = self.config.reviews.clone();
        let mut service = ServiceConfig::new(reviews.free_id(kind), kind);
        service.enabled = kind == ServiceKind::Greptile;
        let id = service.id.clone();
        let message = fl!(
            "settings-providers-reviews-saved",
            service = service.display_name().to_owned()
        );
        reviews.services.push(service);
        self.save_review_services(reviews, Some(id), message, cx);
    }

    /// Removes the selected service and forgets its credential.
    pub(super) fn remove_review_service(&mut self, cx: &mut Context<Self>) {
        let Some(service) = self.selected_review_service().cloned() else {
            return;
        };
        let mut reviews = self.config.reviews.clone();
        reviews.services.retain(|s| s.id != service.id);
        let next = reviews.services.first().map(|s| s.id.clone());
        let store = select_store(reviews.allow_plaintext_credentials);
        let id = service.id.clone();
        // The credential goes whether or not the list saves: a removed
        // service must not leave a token behind.
        cx.background_executor()
            .spawn(async move {
                if let Ok(dir) = credential_dir()
                    && let Err(error) = save(store, &dir, &id, None)
                {
                    tracing::debug!(category = "reviews", %error, "Removed service's credential stayed");
                }
            })
            .detach();
        self.providers.reviews.selected = next.clone();
        self.providers.reviews.reset_status();
        let message = fl!(
            "settings-providers-reviews-removed",
            service = service.display_name().to_owned()
        );
        self.save_review_services(reviews, next, message, cx);
    }

    /// Copies a prompt that has an agent build a review service with the
    /// `sheprd-review-services` skill.
    pub(super) fn copy_build_review_service_prompt(&mut self, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(fl!(
            "settings-providers-reviews-build-own-prompt"
        )));
        self.providers.reviews.error = None;
        self.providers.reviews.message = Some(fl!("settings-providers-reviews-build-own-copied"));
        cx.notify();
    }
}
