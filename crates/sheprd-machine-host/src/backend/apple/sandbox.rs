//! Only the broker starts a sandbox. Keep desktop Bundle readers from
//! opening its overlay as an EFI disk, even if a bundle has extra files.

use crate::{
    Error, Name, Result,
    backend::sandbox_tools,
    configuration::require_regular_non_symlink,
    install::sandbox::Base,
    metadata::{self, BootMetadata, GuestArch},
    store::{self, DISK, IDENTITY},
};
use sheprd_vm::protocol::{Boot, Spec};
use std::{fs, io::Read as _, path::Path};

/// The opaque VZ identifier is a small value. Bound imported data before
/// hashing it and serializing it as a JSON byte array into the XPC request.
const MAX_IDENTITY: usize = 64 * 1024;

/// Rebuilds the tools disk at each cold boot. It lives beside the overlay
/// so it survives the broker and is never copied into an image.
pub fn spec(name: &Name) -> Result<Spec> {
    store::require_installed_name(name)?;
    let folder = store::folder(name)?;
    let guest = metadata::read_in(&folder)?;
    if guest.boot != BootMetadata::LinuxFirecracker
        || guest.arch != GuestArch::Arm64
        || GuestArch::host() != GuestArch::Arm64
    {
        return Err(Error::Hardware);
    }
    let base = Base::find(guest.image.as_ref())?;
    prepare(name, &folder, base)
}

fn prepare(name: &Name, folder: &Path, base: Base) -> Result<Spec> {
    let disk = folder.join(DISK);
    let id = folder.join(IDENTITY);
    for file in [&disk, &id, &base.kernel, &base.disk] {
        require_regular_non_symlink(file, folder)?;
    }
    let mut identity = Vec::new();
    fs::File::open(&id)
        .and_then(|file| {
            file.take(MAX_IDENTITY as u64 + 1)
                .read_to_end(&mut identity)
        })
        .map_err(|source| store::read_error(&id, source))?;
    if identity.is_empty() || identity.len() > MAX_IDENTITY {
        return Err(Error::InvalidMetadata {
            path: id,
            reason: "Invalid sandbox identity length".into(),
        });
    }
    let settings = store::boot_settings(folder, false)?;
    // Replace, never truncate: a previous boot may still hold the old disk,
    // and a pre-existing symlink must never reach a host file.
    let tools = folder.join("sandbox-tools.tar");
    let writing = |source| store::write_error(&tools, source);
    let staged = tempfile::NamedTempFile::new_in(folder).map_err(writing)?;
    sandbox_tools::write(staged.path(), name, &identity).map_err(writing)?;
    staged
        .persist(&tools)
        .map_err(|error| writing(error.error))?;
    Ok(Spec {
        name: name.as_str().to_owned(),
        cpus: settings.cpus,
        memory_gib: settings.memory_gib,
        width: 0,
        height: 0,
        fit: false,
        disk,
        mac_address: String::new(),
        boot: Boot::LinuxSandbox {
            identity,
            kernel: base.kernel,
            base: base.disk,
            tools,
            agent_port: sheprd_machine_protocol::PORT,
        },
        state_file: None,
        resume: false,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::{Display, Settings};
    use std::os::unix::fs::symlink;

    #[test]
    fn boots_the_overlay_offline_with_its_own_identity_and_fresh_tools() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path();
        let base = Base {
            kernel: folder.join("kernel"),
            disk: folder.join("base.img"),
        };
        let name = Name::try_from("box".to_owned()).unwrap();
        let id = folder.join(IDENTITY);
        let disk = folder.join(DISK);
        fs::write(&id, b"unique").unwrap();
        for path in [&disk, &base.kernel, &base.disk] {
            fs::write(path, b"unchanged").unwrap();
        }
        symlink(&base.disk, folder.join("sandbox-tools.tar")).unwrap();
        store::write_settings(
            folder,
            &Settings {
                cpus: 3,
                memory_gib: 5,
                display: Display::Fixed {
                    width: 800,
                    height: 640,
                },
            },
        )
        .unwrap();
        let spec = prepare(&name, folder, base.clone()).unwrap();
        assert_eq!((spec.cpus, spec.memory_gib), (3, 5));
        assert_eq!((spec.width, spec.height), (0, 0));
        assert!(spec.mac_address.is_empty());
        assert!(!spec.fit && !spec.resume && spec.state_file.is_none());
        assert!(spec.allows_port(sheprd_machine_protocol::PORT));
        assert_eq!(spec.disk, disk);
        let Boot::LinuxSandbox {
            identity,
            kernel,
            base: shared,
            tools,
            ..
        } = spec.boot
        else {
            panic!("expected a direct kernel boot");
        };
        assert_eq!(identity, b"unique");
        assert_eq!(kernel, base.kernel);
        assert_eq!(shared, base.disk);
        assert_eq!(fs::read(shared).unwrap(), b"unchanged");
        assert!(fs::metadata(tools).unwrap().len() > 512);
        fs::write(&id, vec![0; MAX_IDENTITY + 1]).unwrap();
        assert!(matches!(
            prepare(&name, folder, base.clone()),
            Err(Error::InvalidMetadata { .. })
        ));
        fs::write(&id, b"unique").unwrap();
        for path in [disk, id] {
            fs::remove_file(&path).unwrap();
            symlink(&base.disk, &path).unwrap();
            assert!(matches!(
                prepare(&name, folder, base.clone()),
                Err(Error::InvalidMetadata { .. })
            ));
            fs::remove_file(&path).unwrap();
            fs::write(&path, b"ok").unwrap();
        }
    }
}
