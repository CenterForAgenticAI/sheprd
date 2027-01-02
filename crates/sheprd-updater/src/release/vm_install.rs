//! Signed installation media for an SSH host. The Linux standalone update
//! contains only the desktop executable. The distro package has the two VM
//! programs, which the receiver extracts without running package scripts.

use crate::{
    Error, Result, UpdateChannel,
    release::{
        Format, RequestProfile, download_verified, find_offer, format::VM_TARGET,
        host::release_identity, read_bounded, request_exact,
    },
};
use std::{fs::File, sync::atomic::AtomicBool};

fn format(target: &str) -> Result<Format> {
    match target {
        VM_TARGET => Ok(Format::Vm),
        "x86_64-unknown-linux-gnu" | "aarch64-unknown-linux-gnu" => Ok(Format::Deb),
        _ => Err(Error::UnsupportedTarget),
    }
}

/// A private, verified archive and the expected checksum for the receiver.
pub struct Archive {
    pub file: File,
    pub sha256: String,
}

/// Blocking. Call only after the user chose to install on this host.
pub fn download(target: &str, progress: impl FnMut(u64, u64)) -> Result<Archive> {
    if cfg!(feature = "mas") {
        return Err(Error::UnsupportedTarget);
    }
    let format = format(target)?;
    let (_, key) = release_identity(crate::APP_VERSION, option_env!("HERDR_UPDATE_PUBLIC_KEY"))?;
    let cancel = &AtomicBool::new(false);
    let offer = find_offer(
        None,
        key,
        UpdateChannel::Stable,
        format,
        target,
        cancel,
        |url, limit| {
            read_bounded(
                request_exact(url, RequestProfile::Metadata, cancel)?
                    .into_body()
                    .into_reader(),
                limit,
                cancel,
            )
        },
    )?
    .ok_or(Error::MissingPlatformAsset)?;
    let stage = tempfile::tempdir()?;
    let path = stage.path().join("archive");
    download_verified(&offer, &path, cancel, progress)?;
    Ok(Archive {
        file: File::open(path)?,
        sha256: offer.asset.sha256,
    })
}

#[cfg(test)]
mod tests {
    use crate::{
        Error,
        release::{Format, vm_install::format},
    };

    #[test]
    fn remote_vm_install_selects_only_signed_assets_containing_vm_programs() {
        assert!(matches!(format("aarch64-apple-darwin"), Ok(Format::Vm)));
        for target in ["x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu"] {
            assert!(matches!(format(target), Ok(Format::Deb)));
        }
        assert!(matches!(
            format("x86_64-apple-darwin"),
            Err(Error::UnsupportedTarget)
        ));
    }
}
