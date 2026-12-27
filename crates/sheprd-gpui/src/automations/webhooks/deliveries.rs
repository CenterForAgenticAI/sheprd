//! What each webhook delivery did, in one line and a color.

use crate::{automations::Look, i18n::fl};
use sheprd_automation::report::WebhookDelivery;

/// A delivery's line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::automations) struct Delivered {
    pub(in crate::automations) text: String,
    pub(in crate::automations) look: Look,
}

impl Delivered {
    pub(in crate::automations) fn of(delivery: &WebhookDelivery) -> Self {
        let (text, look) = match delivery.outcome.as_str() {
            "fired" => match (delivery.run, delivery.late) {
                (Some(run), false) => (fl!("automations-delivery-started", run = run), Look::Ok),
                (Some(run), true) => (
                    fl!("automations-delivery-started-late", run = run),
                    Look::Waiting,
                ),
                (None, _) => (fl!("automations-delivery-accepted"), Look::Paused),
            },
            "filtered" => (skipped(delivery), Look::Paused),
            "nudged" => (fl!("automations-delivery-nudged"), Look::Ok),
            "ping" => (fl!("automations-delivery-ping"), Look::Ok),
            "stale" => (fl!("automations-delivery-stale"), Look::Paused),
            "duplicate" => (fl!("automations-delivery-duplicate"), Look::Paused),
            "requested" => (fl!("automations-delivery-requested"), Look::Paused),
            "unsigned" => (fl!("automations-delivery-unsigned"), Look::Failed),
            "not_github" => (fl!("automations-delivery-not-github"), Look::Failed),
            "rate" | "queue_full" => (fl!("automations-delivery-too-many"), Look::Waiting),
            "no_addresses" => (fl!("automations-delivery-no-addresses"), Look::Waiting),
            // An outcome a newer daemon names.
            _ => (
                fl!(
                    "automations-delivery-other",
                    status = delivery.status.to_string()
                ),
                Look::Paused,
            ),
        };
        Self { text, look }
    }
}

/// Which condition the delivery did not meet.
fn skipped(delivery: &WebhookDelivery) -> String {
    let missed = match delivery.about.missed.as_deref() {
        None => return fl!("automations-delivery-skipped"),
        Some("event") => return fl!("automations-delivery-skipped-event"),
        Some("fork") => return fl!("automations-delivery-skipped-fork"),
        Some(path) => path,
    };
    let field = match missed.rsplit('.').next().unwrap_or(missed) {
        "head_branch" | "ref" => fl!("automations-delivery-field-branch"),
        "conclusion" => fl!("automations-delivery-field-conclusion"),
        "action" => fl!("automations-delivery-field-action"),
        field => field.to_owned(),
    };
    match &delivery.about.found {
        Some(found) => fl!(
            "automations-delivery-skipped-value",
            field = field,
            value = found.as_str()
        ),
        None => fl!("automations-delivery-skipped-missing", field = field),
    }
}

/// `event · action`, as far as the delivery said.
pub(in crate::automations) fn kind(delivery: &WebhookDelivery) -> String {
    let event = if delivery.event.is_empty() {
        fl!("automations-delivery-no-event")
    } else {
        delivery.event.clone()
    };
    if delivery.about.action.is_empty() {
        event
    } else {
        format!("{event} · {}", delivery.about.action)
    }
}
