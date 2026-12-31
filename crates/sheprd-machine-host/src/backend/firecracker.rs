//! Firecracker host backend: headless Linux sandboxes in microVMs.
//!
//! A sandbox starts from three disks. The Ubuntu base is shared by every
//! sandbox and read-only. The tools disk is written at each start and holds
//! the guest's first process, Sheprd Agent, and who the sandbox is. The third
//! is the sandbox's own, and takes everything it writes.
//!
//! It has no network and no screen. The agent answers over vsock.

pub mod config;
pub mod process;
mod snapshot;
mod tools;
pub mod vsock;

use crate::{
    Error, Name, Result, Settings,
    backend::kvm::process::prepare_runtime,
    configuration::require_regular_non_symlink,
    install::sandbox::Base,
    metadata::{self, BootMetadata},
    store::{self, DISK, IDENTITY},
};
use process::FirecrackerProcess;
use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

/// How long a guest may take from power on to its agent answering. It takes
/// about a second on an idle computer.
const BOOT_TIMEOUT: Duration = Duration::from_secs(60);

/// A running sandbox. Dropping it ends its process.
pub struct Sandbox {
    process: FirecrackerProcess,
    agent: PathBuf,
}

impl Sandbox {
    /// Boots machine `name` and returns once its agent takes connections.
    pub fn start(name: &Name) -> Result<Self> {
        store::require_installed_name(name)?;
        let folder = store::folder(name)?;
        let guest = metadata::read_in(&folder)?;
        if guest.boot != BootMetadata::LinuxFirecracker {
            return Err(Error::Framework(format!("{name} is not a sandbox")));
        }
        let base = Base::find(guest.image.as_ref())?;
        if !super::kvm::probe::kvm_usable() {
            return Err(Error::Framework(
                "/dev/kvm is not readable/writable (enable virtualization in BIOS/UEFI or check kvm permissions)"
                    .to_owned(),
            ));
        }
        let (disk, identity_path) = own_files(&folder)?;
        let identity =
            fs::read(&identity_path).map_err(|source| store::read_error(&identity_path, source))?;
        let settings: Settings = store::boot_settings(&folder, guest.capabilities().save_restore)?;

        let runtime = prepare_runtime(name, &folder)?;
        let tools = runtime.dir.join("tools.tar");
        tools::write(&tools, name, &identity)
            .map_err(|source| store::write_error(&tools, source))?;
        let disks = config::Disks {
            kernel: &base.kernel,
            base: &base.disk,
            tools: &tools,
            own: &disk,
        };
        let process = if snapshot::enabled(&settings) {
            snapshot::start(&base.firecracker, &disks, &settings, &runtime)?
        } else {
            let config = runtime.dir.join("vm.json");
            let text = config::build(&disks, &settings, &runtime.agent_sock)?;
            fs::write(&config, text).map_err(|source| store::write_error(&config, source))?;
            FirecrackerProcess::spawn(&base.firecracker, &config, &runtime.dir)?
        };
        vsock::wait(&runtime.agent_sock, BOOT_TIMEOUT, || process.exited())?;
        Ok(Self {
            process,
            agent: runtime.agent_sock,
        })
    }

    /// The socket its agent is reached through, with [`vsock::connect`].
    pub fn agent(&self) -> &PathBuf {
        &self.agent
    }

    pub fn is_running(&self) -> bool {
        self.process.exited().is_none()
    }

    /// Waits up to `limit` for a guest asked to shut down, then ends it.
    pub fn wait_stopped(self, limit: Duration) {
        self.process.wait(limit);
    }
}

/// A sandbox's disk and identity. One that is a link is refused: the guest
/// writes to its disk and reads its identity, so a folder made elsewhere could
/// hand it a file of the host's.
fn own_files(folder: &Path) -> Result<(PathBuf, PathBuf)> {
    let (disk, identity) = (folder.join(DISK), folder.join(IDENTITY));
    require_regular_non_symlink(&disk, folder)?;
    require_regular_non_symlink(&identity, folder)?;
    Ok((disk, identity))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn a_disk_or_identity_that_links_to_a_host_file_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let secret = dir.path().join("secret");
        fs::write(&secret, "host").unwrap();
        for linked in [DISK, IDENTITY] {
            let folder = dir.path().join(format!("linked-{linked}"));
            fs::create_dir(&folder).unwrap();
            fs::write(folder.join(DISK), "disk").unwrap();
            fs::write(folder.join(IDENTITY), "id").unwrap();
            own_files(&folder).unwrap();
            fs::remove_file(folder.join(linked)).unwrap();
            symlink(&secret, folder.join(linked)).unwrap();
            assert!(own_files(&folder).is_err(), "{linked}");
        }
    }
}
