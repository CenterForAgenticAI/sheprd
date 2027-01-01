//! Notification delivery shared by desktop, the notifier and mobile settings.
use serde::Deserialize;

/// Where a notice that passes the policy is presented.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Delivery {
    Off,
    /// In-app toasts, while a window runs.
    App,
    /// The OS notification center.
    #[default]
    System,
}

impl Delivery {
    /// As the config file writes it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::App => "app",
            Self::System => "system",
        }
    }

    /// Where notices go: `delivery` when set. A file from before it keeps
    /// what it chose then: `enabled = true` showed in-app toasts, and
    /// `enabled = false` turned them off unless Herdr's shared delivery was
    /// `system`; without either, Herdr's shared delivery decides. Only a
    /// setup that never chose gets the OS.
    pub fn resolve(explicit: Option<Self>, enabled: Option<bool>, legacy: Option<Self>) -> Self {
        match (explicit, enabled, legacy) {
            (Some(delivery), _, _) => delivery,
            (None, Some(true), _) => Delivery::App,
            (None, Some(false), Some(Delivery::System)) => Delivery::System,
            (None, Some(false), _) => Delivery::Off,
            (None, None, Some(legacy)) => legacy,
            (None, None, None) => Delivery::System,
        }
    }
}

/// Where Herdr's shared `[ui.toast]` in `herdr_config` sent notices, which
/// decided for Sheprd before it had a `delivery` of its own: `system` is the
/// OS, `herdr` (or the older `enabled = true`) in-app toasts, and `off` or
/// `terminal` nothing Sheprd shows. `None` when it says nothing.
pub fn legacy_delivery(herdr_config: &toml::Table) -> Option<Delivery> {
    let toast = herdr_config.get("ui")?.get("toast")?;
    match toast.get("delivery").and_then(toml::Value::as_str) {
        Some("system") => Some(Delivery::System),
        Some("herdr") => Some(Delivery::App),
        Some("off" | "terminal") => Some(Delivery::Off),
        _ => (toast.get("enabled").and_then(toml::Value::as_bool) == Some(true))
            .then_some(Delivery::App),
    }
}
