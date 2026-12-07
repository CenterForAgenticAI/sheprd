//! Beefy droplet presets, live DigitalOcean size/region catalog, and coding
//! agent choices for one-click full Sheprd server deploys.

use serde::{Deserialize, Serialize};
use std::cmp::Ordering;

/// Tag placed on every full Sheprd server droplet so apps can list and destroy
/// them reliably.
pub const SERVER_TAG: &str = "sheprd-server";
/// Secondary tag so existing relay tooling also recognizes the droplet.
pub const RELAY_TAG: &str = "sheprd-relay";
/// Default Ubuntu LTS image slug on DigitalOcean.
pub const DROPLET_IMAGE: &str = "ubuntu-24-04-x64";

/// Instant 1-click beefy presets shown before or alongside the full live size
/// catalog. Designed for running multiple coding agents + builds + relay.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServerPreset {
    Standard,
    #[default]
    Fast,
    Heavy,
    Monster,
    Ultra,
    Max,
}

impl ServerPreset {
    pub const ALL: &[Self] = &[
        Self::Standard,
        Self::Fast,
        Self::Heavy,
        Self::Monster,
        Self::Ultra,
        Self::Max,
    ];

    pub const fn slug(self) -> &'static str {
        match self {
            Self::Standard => "s-4vcpu-8gb",
            Self::Fast => "c-8",
            Self::Heavy => "c-16",
            Self::Monster => "c-32",
            Self::Ultra => "c-48",
            Self::Max => "c-60",
        }
    }

    pub const fn title(self) -> &'static str {
        match self {
            Self::Standard => "Standard",
            Self::Fast => "Fast",
            Self::Heavy => "Heavy",
            Self::Monster => "Monster",
            Self::Ultra => "Ultra",
            Self::Max => "Max",
        }
    }

    pub const fn vcpus(self) -> u32 {
        match self {
            Self::Standard => 4,
            Self::Fast => 8,
            Self::Heavy => 16,
            Self::Monster => 32,
            Self::Ultra => 48,
            Self::Max => 60,
        }
    }

    pub const fn memory_gb(self) -> u32 {
        match self {
            Self::Standard => 8,
            Self::Fast => 16,
            Self::Heavy => 32,
            Self::Monster => 64,
            Self::Ultra => 96,
            Self::Max => 120,
        }
    }

    pub const fn disk_gb(self) -> u32 {
        match self {
            Self::Standard => 160,
            Self::Fast => 100,
            Self::Heavy => 200,
            Self::Monster => 400,
            Self::Ultra => 600,
            Self::Max => 750,
        }
    }

    pub const fn est_monthly_usd(self) -> u32 {
        match self {
            Self::Standard => 48,
            Self::Fast => 168,
            Self::Heavy => 336,
            Self::Monster => 672,
            Self::Ultra => 1008,
            Self::Max => 1260,
        }
    }

    pub fn summary(self) -> String {
        format!(
            "{} vCPU · {} GB RAM · ~${}/mo",
            self.vcpus(),
            self.memory_gb(),
            self.est_monthly_usd()
        )
    }

    pub fn fallback_size(self) -> DropletSize {
        DropletSize {
            slug: self.slug().to_owned(),
            memory_mb: self.memory_gb() * 1024,
            vcpus: self.vcpus(),
            disk_gb: self.disk_gb(),
            price_monthly: f64::from(self.est_monthly_usd()),
            price_hourly: f64::from(self.est_monthly_usd()) / 672.0,
            regions: Vec::new(),
            available: true,
            description: if self == Self::Standard {
                "Basic".to_owned()
            } else {
                "CPU-Optimized".to_owned()
            },
        }
    }
}

/// One DigitalOcean droplet size returned by `GET /v2/sizes`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DropletSize {
    pub slug: String,
    #[serde(rename = "memory")]
    pub memory_mb: u32,
    pub vcpus: u32,
    #[serde(rename = "disk")]
    pub disk_gb: u32,
    pub price_monthly: f64,
    pub price_hourly: f64,
    #[serde(default)]
    pub regions: Vec<String>,
    #[serde(default)]
    pub available: bool,
    #[serde(default)]
    pub description: String,
}

impl DropletSize {
    /// Minimum RAM for running full Sheprd + relay + coding agents comfortably.
    pub const MIN_MEMORY_MB: u32 = 2048;

    pub fn memory_gb(&self) -> u32 {
        (self.memory_mb + 512) / 1024
    }

    pub fn available_in(&self, region: &str) -> bool {
        self.available && (self.regions.is_empty() || self.regions.iter().any(|r| r == region))
    }

    /// Friendly tier name based on DigitalOcean's slug prefix/description.
    pub fn tier(&self) -> &'static str {
        if self.slug.starts_with("c-") || self.slug.starts_with("c2-") {
            "CPU-Optimized"
        } else if self.slug.starts_with("g-") || self.slug.starts_with("gd-") {
            "General Purpose"
        } else if self.slug.starts_with("m-")
            || self.slug.starts_with("m3-")
            || self.slug.starts_with("m6-")
        {
            "Memory-Optimized"
        } else if self.slug.starts_with("so-") || self.slug.starts_with("so1_5-") {
            "Storage-Optimized"
        } else if self.slug.starts_with("gpu-") {
            "GPU"
        } else {
            "Basic"
        }
    }

    pub fn label(&self) -> String {
        format!(
            "{} — {} vCPU · {} GB · {} GB disk (${:.2}/hr · ${:.0}/mo)",
            self.slug,
            self.vcpus,
            self.memory_gb(),
            self.disk_gb,
            self.price_hourly,
            self.price_monthly
        )
    }
}

/// Filters and sorts DigitalOcean sizes for `region`, keeping everything from
/// 2 GB RAM all the way up to the biggest droplets available (sorted by vCPU,
/// then RAM, then monthly price).
pub fn sizes_for_region(sizes: &[DropletSize], region: &str) -> Vec<DropletSize> {
    let mut filtered: Vec<DropletSize> = sizes
        .iter()
        .filter(|size| size.memory_mb >= DropletSize::MIN_MEMORY_MB && size.available_in(region))
        .cloned()
        .collect();
    filtered.sort_by(|a, b| {
        a.vcpus
            .cmp(&b.vcpus)
            .then_with(|| a.memory_mb.cmp(&b.memory_mb))
            .then_with(|| {
                a.price_monthly
                    .partial_cmp(&b.price_monthly)
                    .unwrap_or(Ordering::Equal)
            })
            .then_with(|| a.slug.cmp(&b.slug))
    });
    filtered
}

/// Resolves `desired_slug` against live sizes in `region`. If the exact slug is
/// unavailable in `region`, picks the closest size by vCPU and RAM so a rushed
/// deploy does not fail on regional SKU differences.
pub fn resolve_size_for_region(
    desired_slug: &str,
    region: &str,
    live_sizes: &[DropletSize],
) -> Option<String> {
    if live_sizes.is_empty() {
        return Some(desired_slug.to_owned());
    }
    let available = sizes_for_region(live_sizes, region);
    if available.is_empty() {
        return None;
    }
    if available.iter().any(|size| size.slug == desired_slug) {
        return Some(desired_slug.to_owned());
    }
    let target = live_sizes
        .iter()
        .find(|size| size.slug == desired_slug)
        .map(|size| (size.vcpus, size.memory_mb))
        .or_else(|| {
            ServerPreset::ALL
                .iter()
                .find(|preset| preset.slug() == desired_slug)
                .map(|preset| (preset.vcpus(), preset.memory_gb() * 1024))
        })
        .unwrap_or((8, 16 * 1024));
    available
        .into_iter()
        .min_by_key(|size| {
            let cpu_diff = u64::from(size.vcpus.abs_diff(target.0));
            let mem_diff = u64::from(size.memory_mb.abs_diff(target.1)) / 1024;
            (cpu_diff * 4 + mem_diff, size.price_monthly as u64)
        })
        .map(|size| size.slug)
}

/// One DigitalOcean datacenter region.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DropletRegion {
    pub slug: String,
    pub name: String,
    #[serde(default = "default_true")]
    pub available: bool,
}

fn default_true() -> bool {
    true
}

/// Curated fast-start regions shown immediately before the API responds.
pub fn default_regions() -> Vec<DropletRegion> {
    [
        ("nyc3", "New York 3"),
        ("sfo3", "San Francisco 3"),
        ("nyc1", "New York 1"),
        ("atl1", "Atlanta 1"),
        ("tor1", "Toronto 1"),
        ("lon1", "London 1"),
        ("ams3", "Amsterdam 3"),
        ("fra1", "Frankfurt 1"),
        ("sgp1", "Singapore 1"),
        ("blr1", "Bangalore 1"),
        ("syd1", "Sydney 1"),
    ]
    .into_iter()
    .map(|(slug, name)| DropletRegion {
        slug: slug.to_owned(),
        name: name.to_owned(),
        available: true,
    })
    .collect()
}

/// SSH key registered in the user's DigitalOcean account.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SshKeySummary {
    pub id: u64,
    pub name: String,
    #[serde(default)]
    pub fingerprint: String,
}

/// An existing `sheprd-server` droplet on the user's DigitalOcean account.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DropletSummary {
    pub id: u64,
    pub name: String,
    pub status: String,
    pub region: String,
    pub size_slug: String,
    pub vcpus: u32,
    pub memory_mb: u32,
    pub ipv4: Option<String>,
    pub created_at: String,
}

impl DropletSummary {
    pub fn memory_gb(&self) -> u32 {
        (self.memory_mb + 512) / 1024
    }

    pub fn relay_url(&self) -> Option<String> {
        let ip = self.ipv4.as_deref()?;
        Some(format!("https://{}.sslip.io", ip.replace('.', "-")))
    }
}

/// ACP coding agents installed automatically on the droplet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CodingAgent {
    Claude,
    Codex,
    Copilot,
    Gemini,
    Kimi,
    OpenCode,
    Pi,
}

impl CodingAgent {
    pub const ALL: &[Self] = &[
        Self::Claude,
        Self::Codex,
        Self::OpenCode,
        Self::Gemini,
        Self::Copilot,
        Self::Pi,
        Self::Kimi,
    ];

    pub const fn key(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::Copilot => "copilot",
            Self::Gemini => "gemini",
            Self::Kimi => "kimi",
            Self::OpenCode => "opencode",
            Self::Pi => "pi",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Claude => "Claude Code",
            Self::Codex => "Codex",
            Self::Copilot => "Copilot",
            Self::Gemini => "Gemini CLI",
            Self::Kimi => "Kimi Code",
            Self::OpenCode => "OpenCode",
            Self::Pi => "Pi",
        }
    }
}
