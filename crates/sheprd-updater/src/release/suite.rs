//! Full, signed desktop builds for another user's home directory. The
//! standalone Linux updater archive contains just the main executable.
use crate::release::{
    Asset, Error, Format, MANIFEST_LIMIT, Manifest, RequestProfile, Result, cancelled,
    copy_archive, create_archive, host::release_identity, read_bounded, release_url, repository,
    request, request_exact, verify_manifest,
};
use std::{path::Path, sync::atomic::AtomicBool};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SuiteArchive {
    Mac,
    Deb,
    Arch,
}

impl SuiteArchive {
    fn format(self) -> Format {
        match self {
            Self::Mac => Format::Archive,
            Self::Deb => Format::Deb,
            Self::Arch => Format::Arch,
        }
    }

    fn select(self, manifest: &Manifest, target: &str) -> Result<Asset> {
        if self.format().schema() != manifest.schema {
            return Err(Error::ManifestSchema);
        }
        if self == Self::Mac && target != "universal-apple-darwin" {
            return Err(Error::UnsupportedTarget);
        }
        self.format().select(manifest, target).cloned()
    }
}

/// Fetch this exact release, verifying both manifest and archive before
/// returning the signed SHA-256 for the second check after SSH transfer.
pub fn download_host_suite(
    kind: SuiteArchive,
    target: &str,
    destination: &Path,
    cancel: &AtomicBool,
    progress: impl FnMut(u64, u64),
) -> Result<String> {
    let (version, key) =
        release_identity(crate::APP_VERSION, option_env!("HERDR_UPDATE_PUBLIC_KEY"))?;
    let fetch = |name, limit| {
        repository::fetch(&release_url(version, name), |url| {
            read_bounded(
                request_exact(url, RequestProfile::Metadata, cancel)?
                    .into_body()
                    .into_reader(),
                limit,
                cancel,
            )
        })
    };
    let (listing, signature) = kind.format().manifest();
    let manifest = verify_manifest(
        &fetch(listing, MANIFEST_LIMIT)?,
        &fetch(signature, 64)?,
        key,
        version,
    )?;
    let asset = kind.select(&manifest, target)?;
    let response = request(
        &release_url(version, &asset.name),
        RequestProfile::Archive,
        cancel,
    )?;
    let mut file = create_archive(destination)?;
    copy_archive(
        response.into_body().into_reader(),
        &mut file,
        &asset,
        cancel,
        progress,
    )?;
    file.sync_all().map_err(Error::SyncArchive)?;
    cancelled(cancel)?;
    Ok(asset.sha256)
}

#[cfg(test)]
mod tests {
    use crate::release::{Asset, Format, Manifest, SuiteArchive};
    #[test]
    fn suite_requires_the_full_package_for_the_exact_platform() -> anyhow::Result<()> {
        let target = "aarch64-unknown-linux-gnu";
        let version = "20260920.2";
        for (format, kind) in [
            (Format::Deb, SuiteArchive::Deb),
            (Format::Arch, SuiteArchive::Arch),
            (Format::Archive, SuiteArchive::Mac),
        ] {
            let manifest = Manifest {
                schema: format.schema(),
                version: version.into(),
                assets: vec![Asset {
                    target: target.into(),
                    name: format.name(version, target)?,
                    size: 3,
                    sha256: "a".repeat(64),
                }],
            };
            assert_eq!(
                kind.select(&manifest, target).is_ok(),
                format != Format::Archive
            );
            assert!(kind.select(&manifest, "x86_64-unknown-linux-gnu").is_err());
            assert!(SuiteArchive::Mac.select(&manifest, target).is_err());
        }
        Ok(())
    }
}
