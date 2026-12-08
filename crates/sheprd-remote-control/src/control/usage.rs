//! Bounded LLM provider plan usage snapshots shared between Sheprd, the
//! remote control daemon, and paired phones.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::HashSet;

/// Maximum providers carried in one snapshot.
pub const MAX_PROVIDERS: usize = 64;
/// Maximum limit windows carried per provider.
pub const MAX_WINDOWS: usize = 32;
/// Maximum balances carried per provider.
pub const MAX_BALANCES: usize = 16;
/// Maximum characters for short display fields (labels, emails, plans, errors).
pub const MAX_TEXT_CHARS: usize = 256;
/// Maximum bytes for a provider dashboard or status URL.
pub const MAX_URL_BYTES: usize = 2048;

/// A percentage in `0.00..=100.00`, stored in hundredths of a percent so wire
/// types remain `Eq` without floating-point edge cases (`NaN`, `-0.0`).
#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct Percent(u16);

impl Percent {
    pub const ZERO: Self = Self(0);
    pub const HUNDRED: Self = Self(10_000);

    /// Clamps a finite float to `0.0..=100.0`; non-finite values become zero.
    pub fn from_f32(value: f32) -> Self {
        if !value.is_finite() {
            return Self::ZERO;
        }
        Self((value.clamp(0.0, 100.0) * 100.0).round() as u16)
    }

    pub fn from_f64(value: f64) -> Self {
        if !value.is_finite() {
            return Self::ZERO;
        }
        Self((value.clamp(0.0, 100.0) * 100.0).round() as u16)
    }

    /// Raw value in hundredths of a percent (`0..=10_000`).
    pub const fn basis_points(self) -> u16 {
        self.0
    }

    pub fn as_f64(self) -> f64 {
        f64::from(self.0) / 100.0
    }
}

impl Serialize for Percent {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_f64(self.as_f64())
    }
}

impl<'de> Deserialize<'de> for Percent {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = f64::deserialize(deserializer)?;
        if !value.is_finite() || !(0.0..=100.0).contains(&value) {
            return Err(serde::de::Error::invalid_value(
                serde::de::Unexpected::Float(value),
                &"a finite percentage between 0 and 100",
            ));
        }
        Ok(Self((value * 100.0).round() as u16))
    }
}

/// Snapshot of LLM provider plan usage on one computer.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ProviderUsage {
    /// Whether plan usage is turned on in Sheprd's settings on this computer.
    #[serde(default = "yes")]
    pub enabled: bool,
    /// When the readings were last updated, in milliseconds since the Unix epoch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_ms: Option<u64>,
    /// Whether this computer is currently refreshing provider usage.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub busy: bool,
    /// Host-level error when reading usage failed as a whole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Connected or configured providers on this computer.
    #[serde(default)]
    pub providers: Vec<ProviderReading>,
}

impl Default for ProviderUsage {
    fn default() -> Self {
        Self {
            enabled: true,
            updated_ms: None,
            busy: false,
            error: None,
            providers: Vec::new(),
        }
    }
}

/// One connected or configured AI provider on a computer.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ProviderReading {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<String>,
    #[serde(default)]
    pub windows: Vec<UsageWindow>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub balances: Vec<UsageBalance>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Waiting on macOS Keychain access on the desktop computer.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub access_needed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dashboard_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_url: Option<String>,
}

/// Which rate-limit period a window measures.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WindowKind {
    Session,
    Daily,
    Weekly,
    Monthly,
    #[default]
    #[serde(other)]
    Named,
}

/// One usage limit window (e.g. 5-hour session, daily, weekly, monthly, or model quota).
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct UsageWindow {
    pub kind: WindowKind,
    pub label: String,
    pub used_percent: Percent,
    /// When this window resets, in milliseconds since the Unix epoch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resets_at_ms: Option<u64>,
    /// Window length in seconds, for judging even-spend pace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length_seconds: Option<u64>,
}

/// Money or credits balance reported by a provider.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct UsageBalance {
    pub label: String,
    pub text: String,
    /// Share remaining (`0..=100`) when the balance has a budget total.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remaining_percent: Option<Percent>,
}

impl ProviderUsage {
    pub fn valid(&self) -> bool {
        self.error.as_deref().is_none_or(valid_text)
            && self.providers.len() <= MAX_PROVIDERS
            && self.providers.iter().all(ProviderReading::valid)
            && self
                .providers
                .iter()
                .map(|provider| provider.id.as_str())
                .collect::<HashSet<_>>()
                .len()
                == self.providers.len()
    }
}

impl ProviderReading {
    pub fn valid(&self) -> bool {
        valid_id(&self.id)
            && valid_text(&self.name)
            && self.email.as_deref().is_none_or(valid_text)
            && self.plan.as_deref().is_none_or(valid_text)
            && self.error.as_deref().is_none_or(valid_text)
            && self.dashboard_url.as_deref().is_none_or(valid_https_url)
            && self.status_url.as_deref().is_none_or(valid_https_url)
            && self.windows.len() <= MAX_WINDOWS
            && self.windows.iter().all(UsageWindow::valid)
            && self.balances.len() <= MAX_BALANCES
            && self.balances.iter().all(UsageBalance::valid)
    }
}

impl UsageWindow {
    pub fn valid(&self) -> bool {
        valid_text(&self.label) && self.length_seconds != Some(0)
    }
}

impl UsageBalance {
    pub fn valid(&self) -> bool {
        valid_text(&self.label) && valid_text(&self.text)
    }
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

fn valid_text(text: &str) -> bool {
    !text.is_empty()
        && text.chars().count() <= MAX_TEXT_CHARS
        && !text.chars().any(char::is_control)
}

fn valid_https_url(raw: &str) -> bool {
    raw.len() <= MAX_URL_BYTES
        && !raw.chars().any(|c| c.is_control() || c.is_whitespace())
        && url::Url::parse(raw).is_ok_and(|url| {
            url.scheme() == "https"
                && url.host_str().is_some_and(|host| !host.is_empty())
                && url.username().is_empty()
                && url.password().is_none()
        })
}

fn yes() -> bool {
    true
}

/// Truncates a string to at most `MAX_TEXT_CHARS` characters, stripping control
/// characters so provider strings never fail validation.
pub fn clean_text(raw: &str) -> Option<String> {
    let cleaned: String = raw
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut out: String = trimmed.chars().take(MAX_TEXT_CHARS).collect();
    if trimmed.chars().count() > MAX_TEXT_CHARS {
        out.pop();
        out.push('…');
    }
    Some(out)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
