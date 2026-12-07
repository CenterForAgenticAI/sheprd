//! Multi-provider server presets, live size/region catalog, architecture
//! filters (x86_64 & ARM64), and coding agent choices for one-click full
//! Sheprd server deploys across DigitalOcean, Hetzner, Linode, and Vultr.

use serde::{Deserialize, Serialize};
use std::cmp::Ordering;

/// Tag/label placed on every full Sheprd server so apps can list and destroy
/// them reliably.
pub const SERVER_TAG: &str = "sheprd-server";
/// Secondary tag/label so existing relay tooling also recognizes the server.
pub const RELAY_TAG: &str = "sheprd-relay";
/// Default Ubuntu LTS image slug on DigitalOcean.
pub const DROPLET_IMAGE: &str = "ubuntu-24-04-x64";

/// Supported cloud VPS providers for one-click full Sheprd server deploys.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServerProvider {
    #[default]
    DigitalOcean,
    Hetzner,
    Linode,
    Vultr,
}

impl ServerProvider {
    pub const ALL: &[Self] = &[Self::DigitalOcean, Self::Hetzner, Self::Linode, Self::Vultr];

    pub const fn id(self) -> &'static str {
        match self {
            Self::DigitalOcean => "digitalocean",
            Self::Hetzner => "hetzner",
            Self::Linode => "linode",
            Self::Vultr => "vultr",
        }
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::DigitalOcean => "DigitalOcean",
            Self::Hetzner => "Hetzner",
            Self::Linode => "Linode",
            Self::Vultr => "Vultr",
        }
    }

    pub const fn instance_noun(self) -> &'static str {
        match self {
            Self::DigitalOcean => "droplet",
            Self::Hetzner => "server",
            Self::Linode => "Linode",
            Self::Vultr => "instance",
        }
    }

    pub const fn default_region(self) -> &'static str {
        match self {
            Self::DigitalOcean => "nyc3",
            Self::Hetzner => "nbg1",
            Self::Linode => "us-east",
            Self::Vultr => "ewr",
        }
    }

    pub const fn tokens_url(self) -> &'static str {
        match self {
            Self::DigitalOcean => "https://cloud.digitalocean.com/account/api/tokens",
            Self::Hetzner => "https://console.hetzner.cloud",
            Self::Linode => "https://cloud.linode.com/profile/tokens",
            Self::Vultr => "https://my.vultr.com/settings/#settingsapi",
        }
    }

    pub const fn oauth_apps_url(self) -> Option<&'static str> {
        match self {
            Self::DigitalOcean => None, // Dynamic Client Registration (RFC 7591)
            Self::Hetzner => None,      // Hetzner Cloud API does not support OAuth 2.0
            Self::Linode => Some("https://cloud.linode.com/profile/clients"),
            Self::Vultr => Some("https://my.vultr.com/settings/#settingsapi"),
        }
    }

    pub const fn token_placeholder(self) -> &'static str {
        match self {
            Self::DigitalOcean => "dop_v1_…",
            Self::Hetzner => "Hetzner project API token…",
            Self::Linode => "Linode personal access token…",
            Self::Vultr => "Vultr API key…",
        }
    }

    /// Whether the provider offers both x86_64 and ARM64 instances worth toggling.
    pub const fn supports_arch_choice(self) -> bool {
        matches!(self, Self::Hetzner)
    }

    /// Whether the provider's API supports OAuth 2.0 sign-in at all.
    pub const fn supports_oauth(self) -> bool {
        matches!(self, Self::DigitalOcean | Self::Linode | Self::Vultr)
    }

    pub const fn currency(self) -> Currency {
        match self {
            Self::Hetzner => Currency::Eur,
            Self::DigitalOcean | Self::Linode | Self::Vultr => Currency::Usd,
        }
    }

    pub const fn token_hint(self) -> &'static str {
        match self {
            Self::DigitalOcean => {
                "Paste a DigitalOcean Personal Access Token with Read & Write scopes."
            }
            Self::Hetzner => {
                "Hetzner Cloud does not offer OAuth. Create a Read & Write API token in Hetzner Console (Project → Security → API Tokens)."
            }
            Self::Linode => {
                "Paste a Linode Personal Access Token with Linodes (Read/Write) and Account (Read Only) scopes."
            }
            Self::Vultr => {
                "Paste a Vultr API key. For mobile use, allow All IPv4/IPv6 in Vultr API Access Control."
            }
        }
    }
}

/// Billing currency reported by a provider.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Currency {
    #[default]
    Usd,
    Eur,
}

impl Currency {
    pub const fn symbol(self) -> &'static str {
        match self {
            Self::Usd => "$",
            Self::Eur => "€",
        }
    }
}

/// CPU architecture of a cloud server size.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CpuArch {
    #[default]
    X86_64,
    Arm64,
}

impl CpuArch {
    pub const fn label(self) -> &'static str {
        match self {
            Self::X86_64 => "x86",
            Self::Arm64 => "ARM64",
        }
    }
}

/// User-selectable architecture filter/preference (primarily for Hetzner, which
/// offers both ultra-cheap Ampere ARM64 `cax*` and beefy x86 dedicated `ccx*`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArchFilter {
    #[default]
    All,
    Arm64,
    X86_64,
}

impl ArchFilter {
    pub const ALL: &[Self] = &[Self::All, Self::Arm64, Self::X86_64];

    pub const fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Arm64 => "ARM64 (Ampere)",
            Self::X86_64 => "x86 (Dedicated)",
        }
    }

    pub const fn matches(self, arch: CpuArch) -> bool {
        match self {
            Self::All => true,
            Self::Arm64 => matches!(arch, CpuArch::Arm64),
            Self::X86_64 => matches!(arch, CpuArch::X86_64),
        }
    }
}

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

    /// DigitalOcean slug (kept for backwards compatibility).
    pub const fn slug(self) -> &'static str {
        self.slug_for(ServerProvider::DigitalOcean, ArchFilter::All)
    }

    /// Preferred SKU slug for `(provider, arch_filter)`.
    pub const fn slug_for(self, provider: ServerProvider, arch: ArchFilter) -> &'static str {
        match provider {
            ServerProvider::DigitalOcean => match self {
                Self::Standard => "s-4vcpu-8gb",
                Self::Fast => "c-8",
                Self::Heavy => "c-16",
                Self::Monster => "c-32",
                Self::Ultra => "c-48",
                Self::Max => "c-60",
            },
            ServerProvider::Hetzner => match arch {
                ArchFilter::Arm64 => match self {
                    Self::Standard => "cax21",
                    Self::Fast => "cax31",
                    Self::Heavy => "cax41",
                    // Hetzner ARM64 tops out at cax41 (16 vCPU); higher presets use cax41 when ARM64-only.
                    Self::Monster | Self::Ultra | Self::Max => "cax41",
                },
                ArchFilter::X86_64 => match self {
                    Self::Standard => "cpx31",
                    Self::Fast => "ccx23",
                    Self::Heavy => "ccx33",
                    Self::Monster => "ccx43",
                    Self::Ultra => "ccx53",
                    Self::Max => "ccx63",
                },
                ArchFilter::All => match self {
                    // Best of both: ultra-cheap ARM64 up to 16 vCPU, x86 Dedicated beyond.
                    Self::Standard => "cax21",
                    Self::Fast => "cax31",
                    Self::Heavy => "cax41",
                    Self::Monster => "ccx43",
                    Self::Ultra => "ccx53",
                    Self::Max => "ccx63",
                },
            },
            ServerProvider::Linode => match self {
                Self::Standard => "g6-standard-4",
                Self::Fast => "g6-dedicated-8",
                Self::Heavy => "g6-dedicated-16",
                Self::Monster => "g6-dedicated-32",
                Self::Ultra => "g6-dedicated-48",
                Self::Max => "g6-dedicated-64",
            },
            ServerProvider::Vultr => match self {
                Self::Standard => "vc2-4c-8gb",
                Self::Fast => "voc-c-8c-16gb-150s-amd",
                Self::Heavy => "voc-c-16c-32gb-300s-amd",
                Self::Monster => "voc-c-32c-64gb-600s-amd",
                Self::Ultra => "voc-c-48c-96gb-900s-amd",
                Self::Max => "voc-c-64c-128gb-1200s-amd",
            },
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
        self.summary_for(ServerProvider::DigitalOcean, ArchFilter::All)
    }

    pub fn summary_for(self, provider: ServerProvider, arch: ArchFilter) -> String {
        let fb = self.fallback_size_for(provider, arch);
        let arch_tag = if provider.supports_arch_choice() {
            format!(" · {}", fb.architecture.label())
        } else {
            String::new()
        };
        format!(
            "{} vCPU · {} GB{} · ~{}{:.0}/mo",
            fb.vcpus,
            fb.memory_gb(),
            arch_tag,
            fb.currency.symbol(),
            fb.price_monthly
        )
    }

    pub fn fallback_size(self) -> ServerSize {
        self.fallback_size_for(ServerProvider::DigitalOcean, ArchFilter::All)
    }

    pub fn fallback_size_for(self, provider: ServerProvider, arch: ArchFilter) -> ServerSize {
        let slug = self.slug_for(provider, arch).to_owned();
        match provider {
            ServerProvider::DigitalOcean => ServerSize {
                slug,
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
                currency: Currency::Usd,
                architecture: CpuArch::X86_64,
            },
            ServerProvider::Hetzner => {
                let is_arm = slug.starts_with("cax");
                let (vcpus, mem_gb, disk_gb, eur_mo, desc) = match slug.as_str() {
                    "cax21" => (4, 8, 80, 6.49, "Ampere ARM64"),
                    "cax31" => (8, 16, 160, 12.49, "Ampere ARM64"),
                    "cax41" => (16, 32, 320, 24.49, "Ampere ARM64"),
                    "cpx31" => (4, 8, 160, 13.49, "Shared x86"),
                    "ccx23" => (4, 16, 160, 24.49, "Dedicated x86"),
                    "ccx33" => (8, 32, 240, 48.49, "Dedicated x86"),
                    "ccx43" => (16, 64, 360, 96.49, "Dedicated x86"),
                    "ccx53" => (32, 128, 600, 192.49, "Dedicated x86"),
                    _ => (48, 192, 960, 288.49, "Dedicated x86"),
                };
                ServerSize {
                    slug,
                    memory_mb: mem_gb * 1024,
                    vcpus,
                    disk_gb,
                    price_monthly: eur_mo,
                    price_hourly: eur_mo / 672.0,
                    regions: Vec::new(),
                    available: true,
                    description: desc.to_owned(),
                    currency: Currency::Eur,
                    architecture: if is_arm {
                        CpuArch::Arm64
                    } else {
                        CpuArch::X86_64
                    },
                }
            }
            ServerProvider::Linode => {
                let (vcpus, mem_gb, disk_gb, usd_mo, desc) = match self {
                    Self::Standard => (4, 8, 160, 48.0, "Shared CPU"),
                    Self::Fast => (8, 16, 320, 144.0, "Dedicated CPU"),
                    Self::Heavy => (16, 32, 640, 288.0, "Dedicated CPU"),
                    Self::Monster => (32, 64, 1280, 576.0, "Dedicated CPU"),
                    Self::Ultra => (48, 96, 1920, 864.0, "Dedicated CPU"),
                    Self::Max => (64, 128, 2500, 1152.0, "Dedicated CPU"),
                };
                ServerSize {
                    slug,
                    memory_mb: mem_gb * 1024,
                    vcpus,
                    disk_gb,
                    price_monthly: usd_mo,
                    price_hourly: usd_mo / 730.0,
                    regions: Vec::new(),
                    available: true,
                    description: desc.to_owned(),
                    currency: Currency::Usd,
                    architecture: CpuArch::X86_64,
                }
            }
            ServerProvider::Vultr => {
                let (vcpus, mem_gb, disk_gb, usd_mo, desc) = match self {
                    Self::Standard => (4, 8, 160, 48.0, "Regular Cloud"),
                    Self::Fast => (8, 16, 150, 160.0, "CPU Optimized"),
                    Self::Heavy => (16, 32, 300, 320.0, "CPU Optimized"),
                    Self::Monster => (32, 64, 600, 640.0, "CPU Optimized"),
                    Self::Ultra => (48, 96, 900, 960.0, "CPU Optimized"),
                    Self::Max => (64, 128, 1200, 1280.0, "CPU Optimized"),
                };
                ServerSize {
                    slug,
                    memory_mb: mem_gb * 1024,
                    vcpus,
                    disk_gb,
                    price_monthly: usd_mo,
                    price_hourly: usd_mo / 672.0,
                    regions: Vec::new(),
                    available: true,
                    description: desc.to_owned(),
                    currency: Currency::Usd,
                    architecture: CpuArch::X86_64,
                }
            }
        }
    }
}

/// One cloud server size normalized across DigitalOcean, Hetzner, Linode, and Vultr.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ServerSize {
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
    #[serde(default = "default_true")]
    pub available: bool,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub currency: Currency,
    #[serde(default)]
    pub architecture: CpuArch,
}

/// Backwards-compatible alias for `ServerSize`.
pub type DropletSize = ServerSize;

impl ServerSize {
    /// Minimum RAM for running full Sheprd + relay + coding agents comfortably.
    pub const MIN_MEMORY_MB: u32 = 2048;

    pub fn memory_gb(&self) -> u32 {
        (self.memory_mb + 512) / 1024
    }

    pub fn available_in(&self, region: &str) -> bool {
        self.available && (self.regions.is_empty() || self.regions.iter().any(|r| r == region))
    }

    /// Friendly tier name based on description or SKU prefix.
    pub fn tier(&self) -> &str {
        if !self.description.trim().is_empty() {
            return self.description.as_str();
        }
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
        } else if self.slug.starts_with("cax") {
            "Ampere ARM64"
        } else if self.slug.starts_with("ccx") {
            "Dedicated x86"
        } else if self.slug.starts_with("cpx") || self.slug.starts_with("cx") {
            "Shared x86"
        } else {
            "Basic"
        }
    }

    pub fn label(&self) -> String {
        let sym = self.currency.symbol();
        let arch = if self.architecture == CpuArch::Arm64 {
            " · ARM64"
        } else {
            ""
        };
        format!(
            "{} — {} vCPU · {} GB · {} GB disk{} ({sym}{:.2}/hr · {sym}{:.0}/mo)",
            self.slug,
            self.vcpus,
            self.memory_gb(),
            self.disk_gb,
            arch,
            self.price_hourly,
            self.price_monthly
        )
    }
}

/// Filters and sorts sizes for `region` (and optional `arch`), keeping
/// everything from 2 GB RAM up to the biggest servers available.
pub fn sizes_for_region_and_arch(
    sizes: &[ServerSize],
    region: &str,
    arch: ArchFilter,
) -> Vec<ServerSize> {
    let mut filtered: Vec<ServerSize> = sizes
        .iter()
        .filter(|size| {
            size.memory_mb >= ServerSize::MIN_MEMORY_MB
                && size.available_in(region)
                && arch.matches(size.architecture)
        })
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

/// Filters and sorts sizes for `region` across all architectures.
pub fn sizes_for_region(sizes: &[ServerSize], region: &str) -> Vec<ServerSize> {
    sizes_for_region_and_arch(sizes, region, ArchFilter::All)
}

/// Resolves `desired_slug` against live sizes in `region` (respecting `arch`
/// when possible). Falls back to the closest size by vCPU and RAM.
pub fn resolve_size_for_region_and_arch(
    provider: ServerProvider,
    desired_slug: &str,
    region: &str,
    arch: ArchFilter,
    live_sizes: &[ServerSize],
) -> Option<String> {
    if live_sizes.is_empty() {
        return Some(desired_slug.to_owned());
    }
    let mut available = sizes_for_region_and_arch(live_sizes, region, arch);
    if available.is_empty() && arch != ArchFilter::All {
        available = sizes_for_region(live_sizes, region);
    }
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
                .find(|preset| {
                    preset.slug_for(provider, arch) == desired_slug
                        || preset.slug_for(provider, ArchFilter::All) == desired_slug
                })
                .map(|preset| {
                    let fb = preset.fallback_size_for(provider, arch);
                    (fb.vcpus, fb.memory_mb)
                })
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

/// Backwards-compatible DigitalOcean size resolution helper.
pub fn resolve_size_for_region(
    desired_slug: &str,
    region: &str,
    live_sizes: &[ServerSize],
) -> Option<String> {
    resolve_size_for_region_and_arch(
        ServerProvider::DigitalOcean,
        desired_slug,
        region,
        ArchFilter::All,
        live_sizes,
    )
}

/// One datacenter region normalized across providers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerRegion {
    pub slug: String,
    pub name: String,
    #[serde(default = "default_true")]
    pub available: bool,
}

/// Backwards-compatible alias for `ServerRegion`.
pub type DropletRegion = ServerRegion;

fn default_true() -> bool {
    true
}

/// Curated fast-start regions shown immediately before the API responds.
pub fn default_regions_for(provider: ServerProvider) -> Vec<ServerRegion> {
    let pairs: &[(&str, &str)] = match provider {
        ServerProvider::DigitalOcean => &[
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
        ],
        ServerProvider::Hetzner => &[
            ("nbg1", "Nuremberg (EU)"),
            ("fsn1", "Falkenstein (EU)"),
            ("hel1", "Helsinki (EU)"),
            ("ash", "Ashburn (US East)"),
            ("hil", "Hillsboro (US West)"),
            ("sin", "Singapore (APAC)"),
        ],
        ServerProvider::Linode => &[
            ("us-east", "Newark, NJ"),
            ("us-ord", "Chicago, IL"),
            ("us-sea", "Seattle, WA"),
            ("us-lax", "Los Angeles, CA"),
            ("us-mia", "Miami, FL"),
            ("eu-central", "Frankfurt, DE"),
            ("eu-west", "London, UK"),
            ("fr-par", "Paris, FR"),
            ("ap-south", "Singapore, SG"),
            ("ap-northeast", "Tokyo, JP"),
            ("ap-southeast", "Sydney, AU"),
        ],
        ServerProvider::Vultr => &[
            ("ewr", "New Jersey (US East)"),
            ("ord", "Chicago (US Central)"),
            ("sjc", "Silicon Valley (US West)"),
            ("sea", "Seattle (US West)"),
            ("lhr", "London (UK)"),
            ("ams", "Amsterdam (NL)"),
            ("fra", "Frankfurt (DE)"),
            ("sgp", "Singapore (SG)"),
            ("nrt", "Tokyo (JP)"),
            ("syd", "Sydney (AU)"),
            ("sao", "São Paulo (BR)"),
        ],
    };
    pairs
        .iter()
        .map(|(slug, name)| ServerRegion {
            slug: (*slug).to_owned(),
            name: (*name).to_owned(),
            available: true,
        })
        .collect()
}

/// DigitalOcean default regions (backwards-compatible wrapper).
pub fn default_regions() -> Vec<ServerRegion> {
    default_regions_for(ServerProvider::DigitalOcean)
}

/// SSH key registered in the user's cloud account.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SshKeySummary {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub fingerprint: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub public_key: Option<String>,
}

/// An existing `sheprd-server` VM on the user's cloud account.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerSummary {
    #[serde(default)]
    pub provider: ServerProvider,
    pub id: String,
    pub name: String,
    pub status: String,
    pub region: String,
    pub size_slug: String,
    pub vcpus: u32,
    pub memory_mb: u32,
    pub ipv4: Option<String>,
    pub created_at: String,
}

/// Backwards-compatible alias for `ServerSummary`.
pub type DropletSummary = ServerSummary;

impl ServerSummary {
    pub fn memory_gb(&self) -> u32 {
        (self.memory_mb + 512) / 1024
    }

    pub fn relay_url(&self) -> Option<String> {
        let ip = self.ipv4.as_deref()?;
        Some(format!("https://{}.sslip.io", ip.replace('.', "-")))
    }

    /// True once the VM is running/active and has a non-placeholder public IPv4.
    pub fn is_ready(&self) -> bool {
        let status_ok = matches!(
            self.status.to_ascii_lowercase().as_str(),
            "active" | "running"
        );
        let ip_ok = self
            .ipv4
            .as_deref()
            .is_some_and(|ip| !ip.is_empty() && ip != "0.0.0.0");
        status_ok && ip_ok
    }
}

/// ACP coding agents installed automatically on the server.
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
