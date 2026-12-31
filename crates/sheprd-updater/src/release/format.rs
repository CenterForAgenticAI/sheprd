//! The installed format chooses the signed asset, never the host distribution.
use super::{Error, Product, Result};

/// Legacy and current publication names. These are the only exact aliases an
/// installed compatibility client accepts; manifests retain their schemas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Naming {
    Herdr,
    Sheprd,
}

impl Naming {
    pub(crate) const ALL: &[Self] = &[Self::Herdr, Self::Sheprd];

    pub(crate) fn name(self, legacy: String) -> String {
        match self {
            Self::Herdr => legacy,
            Self::Sheprd => legacy
                .replacen("herdr-gpui-", "sheprd-", 1)
                .replacen("Herdr-", "Sheprd-", 1)
                .replacen("herdr-remote-control-", "sheprd-remote-control-", 1),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) enum Format {
    Archive,
    Deb,
    Rpm,
    Arch,
    /// The per-user Windows `-setup.exe`, listed in its own signed manifest so
    /// installed macOS and Linux clients never see a target they reject.
    Installer,
    /// The standalone Sheprd VM app, in releases of its own.
    Vm,
}

/// The Windows targets a release publishes an installer for.
pub(crate) const WINDOWS_TARGETS: [&str; 2] = ["x86_64-pc-windows-msvc", "aarch64-pc-windows-msvc"];

/// Sheprd VM runs on Apple silicon only.
pub(crate) const VM_TARGET: &str = "aarch64-apple-darwin";

impl Format {
    /// What a copy outside any package manager updates from.
    #[cfg_attr(not(unix), allow(dead_code))]
    pub(crate) fn standalone(product: Product) -> Self {
        match product {
            Product::Sheprd => Self::Archive,
            Product::Vm => Self::Vm,
        }
    }

    /// Whose releases carry it.
    pub(crate) fn product(self) -> Product {
        match self {
            Self::Vm => Product::Vm,
            Self::Archive | Self::Deb | Self::Rpm | Self::Arch | Self::Installer => Product::Sheprd,
        }
    }

    pub(crate) fn accepts(self, version: &str, target: &str, name: &str) -> bool {
        self.name(version, target).is_ok_and(|legacy| {
            Naming::ALL
                .iter()
                .any(|naming| naming.name(legacy.clone()) == name)
        })
    }

    /// The manifest has already rejected duplicate format/target slots, even
    /// when one uses the legacy spelling and the other the future spelling.
    pub(crate) fn select<'a>(
        self,
        manifest: &'a super::Manifest,
        target: &str,
    ) -> Result<&'a super::Asset> {
        manifest
            .assets
            .iter()
            .find(|asset| {
                asset.target == target && self.accepts(&manifest.version, target, &asset.name)
            })
            .ok_or(Error::MissingPlatformAsset)
    }

    pub(crate) fn name(self, version: &str, target: &str) -> Result<String> {
        match self {
            Self::Archive => super::asset_name(version, target),
            Self::Installer if WINDOWS_TARGETS.contains(&target) => {
                Ok(format!("Herdr-{version}-{target}-setup.exe"))
            }
            Self::Vm if target == VM_TARGET => {
                Ok(format!("Sheprd-VM-{version}-arm64-apple-darwin.app.tar.gz"))
            }
            Self::Installer | Self::Vm => Err(Error::UnsupportedTarget),
            Self::Deb | Self::Rpm | Self::Arch => {
                if !matches!(
                    target,
                    "x86_64-unknown-linux-gnu" | "aarch64-unknown-linux-gnu"
                ) {
                    return Err(Error::UnsupportedTarget);
                }
                let extension = match self {
                    Self::Deb => "deb",
                    Self::Rpm => "rpm",
                    _ => "pkg.tar.zst",
                };
                Ok(format!("Herdr-{version}-{target}.{extension}"))
            }
        }
    }

    pub(crate) fn manifest(self) -> (&'static str, &'static str) {
        match self {
            Self::Archive => ("update-manifest.json", "update-manifest.sig"),
            Self::Installer => ("windows-manifest.json", "windows-manifest.sig"),
            Self::Vm => ("vm-update-manifest.json", "vm-update-manifest.sig"),
            Self::Deb | Self::Rpm | Self::Arch => ("package-manifest.json", "package-manifest.sig"),
        }
    }

    /// The manifest schema that lists this format's assets.
    pub(crate) fn schema(self) -> u32 {
        match self {
            Self::Archive => 1,
            Self::Deb | Self::Rpm | Self::Arch => 2,
            Self::Installer => 3,
            // 4 to 6 are the host builds (`host.rs`, `host_chat.rs`, `host_agent.rs`).
            Self::Vm => 7,
        }
    }
}
