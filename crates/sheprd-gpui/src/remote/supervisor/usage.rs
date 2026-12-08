//! Local LLM provider usage published to `sheprd-remote-control` so paired
//! phones can view connected providers, daily/weekly limits, and overuse pace.

use super::*;
use crate::{
    SheprdWindow,
    usage::{
        Host, Reading,
        model::{Balance, Kind, Section, Window},
        text,
    },
};
use gpui::Context;
use sheprd_remote_control::control::usage::{
    MAX_BALANCES, MAX_PROVIDERS, MAX_WINDOWS, Percent, ProviderReading, ProviderUsage,
    UsageBalance, UsageWindow, WindowKind, clean_text,
};
use std::time::{SystemTime, UNIX_EPOCH};

impl Supervisor {
    /// Returns and clears whether a phone asked this desktop to refresh usage.
    pub(crate) fn take_usage_refresh(cx: &mut App) -> bool {
        if !cx.has_global::<Self>() {
            return false;
        }
        std::mem::take(&mut cx.global_mut::<Self>().usage_refresh_requested)
    }
}

impl SheprdWindow {
    pub(crate) fn publish_remote_usage(&self, cx: &mut Context<Self>) {
        let Some(supervisor) = cx.try_global::<Supervisor>() else {
            return;
        };
        if !supervisor.config.enabled || !matches!(supervisor.health, Health::Running(_)) {
            return;
        }
        let Some(update) = self.build_remote_usage() else {
            return;
        };
        if !update.valid() {
            return;
        }
        let supervisor = cx.global_mut::<Supervisor>();
        if supervisor.usage.as_deref() != Some(&update) {
            supervisor.usage = Some(Arc::new(update));
            supervisor.poke = true;
        }
    }

    fn build_remote_usage(&self) -> Option<ProviderUsage> {
        if !self.config.usage.show {
            return Some(ProviderUsage {
                enabled: false,
                updated_ms: None,
                busy: false,
                error: None,
                providers: Vec::new(),
            });
        }
        let entry = self.usage.entry(&Host::Local)?;
        let tracking_local = self
            .endpoints
            .get(self.selected_endpoint)
            .and_then(|endpoint| Host::of(&endpoint.connection.target))
            == Some(Host::Local);
        let providers: Vec<ProviderReading> = entry
            .tabs(&self.config.usage)
            .into_iter()
            .take(MAX_PROVIDERS)
            .filter_map(provider_reading)
            .collect();
        Some(ProviderUsage {
            enabled: true,
            updated_ms: entry.updated.and_then(system_time_ms),
            busy: tracking_local && self.usage.busy(),
            error: entry
                .error
                .as_deref()
                .and_then(|error| clean_text(&error.to_string())),
            providers,
        })
    }
}

pub(super) fn provider_reading(reading: &Reading) -> Option<ProviderReading> {
    let provider = reading.provider;
    let meta = provider.service().meta();
    let name = clean_text(meta.name)?;
    let report = reading.report.as_ref();
    let windows: Vec<UsageWindow> = report
        .map(|report| {
            let extra = report.sections.iter().filter_map(|section| match section {
                Section::Limit(window) => Some(window),
                _ => None,
            });
            report
                .windows
                .iter()
                .chain(extra)
                .take(MAX_WINDOWS)
                .filter_map(usage_window)
                .collect()
        })
        .unwrap_or_default();
    let balances: Vec<UsageBalance> = report
        .map(|report| {
            report
                .balances
                .iter()
                .take(MAX_BALANCES)
                .filter_map(usage_balance)
                .collect()
        })
        .unwrap_or_default();
    let email = report
        .and_then(|report| report.account.email.as_ref())
        .and_then(|value| clean_text(&text::english(value)));
    let plan = report
        .and_then(|report| report.account.plan.as_ref())
        .and_then(|value| clean_text(&text::english(value)));
    let error = if reading.access.is_some() {
        None
    } else {
        reading
            .error
            .as_deref()
            .and_then(|error| clean_text(&error.to_string()))
    };
    Some(ProviderReading {
        id: provider.id().to_owned(),
        name,
        email,
        plan,
        windows,
        balances,
        error,
        access_needed: reading.access.is_some(),
        dashboard_url: meta.dashboard.map(str::to_owned),
        status_url: meta.status_page.map(str::to_owned),
    })
}

fn usage_window(window: &Window) -> Option<UsageWindow> {
    let kind = match &window.kind {
        Kind::Session => WindowKind::Session,
        Kind::Daily => WindowKind::Daily,
        Kind::Weekly => WindowKind::Weekly,
        Kind::Monthly => WindowKind::Monthly,
        Kind::Named(_) => WindowKind::Named,
    };
    let label = clean_text(&text::english_title(&window.kind))?;
    Some(UsageWindow {
        kind,
        label,
        used_percent: Percent::from_f32(window.used),
        resets_at_ms: window.resets_at.and_then(system_time_ms),
        length_seconds: window
            .length
            .map(|duration| duration.as_secs())
            .filter(|secs| *secs > 0),
    })
}

fn usage_balance(balance: &Balance) -> Option<UsageBalance> {
    let label = clean_text(&text::english(&balance.label))?;
    let text = clean_text(&balance.text())?;
    let remaining_percent = balance
        .total
        .filter(|total| *total > 0.0 && total.is_finite())
        .map(|total| Percent::from_f64((balance.amount / total) * 100.0));
    Some(UsageBalance {
        label,
        text,
        remaining_percent,
    })
}

fn system_time_ms(time: SystemTime) -> Option<u64> {
    u64::try_from(time.duration_since(UNIX_EPOCH).ok()?.as_millis()).ok()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
