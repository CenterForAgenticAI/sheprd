//! Host virtual machine backend abstraction and native implementation.

mod host;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(any(target_os = "linux", all(test, target_os = "macos")))]
mod serial;

pub use host::HostBackend;
#[cfg(target_os = "macos")]
pub use macos::vm_service;

use crate::{Result, install::Install};
use sheprd_machine_broker_client::protocol::{
    CapacityInfo, GuestOs, ImageInfo, MachineState, NetworkPolicy, ProjectShare,
};
use sheprd_machine_host::Name;
use sheprd_machine_protocol::Request as AgentRequest;
use std::sync::Arc;

/// Only a canonical checkout root explicitly selected by the local launcher.
/// Do not expand to a parent checkout or follow a .git indirection.
pub(crate) fn validate_project(root: &std::path::Path) -> Result<()> {
    if !root.is_absolute()
        || root.parent().is_none()
        || root.to_str().is_none()
        || root.canonicalize()? != root
        || !root.is_dir()
        || std::env::var_os("HOME")
            .and_then(|home| std::fs::canonicalize(home).ok())
            .as_deref()
            == Some(root)
        || !root
            .join(".git")
            .symlink_metadata()
            .is_ok_and(|m| m.is_dir() || m.is_file())
    {
        return Err(crate::Error::InvalidRequest(
            "select a Git checkout root other than the home or filesystem root".into(),
        ));
    }
    Ok(())
}

pub(crate) fn validate_share(share: &ProjectShare) -> Result<()> {
    validate_project(&share.root)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let current = share.root.symlink_metadata()?;
        if current.is_dir() && (current.dev(), current.ino()) == (share.device, share.inode) {
            return Ok(());
        }
    }
    Err(crate::Error::InvalidRequest(
        "the authorized checkout changed, restart the stdio server".into(),
    ))
}

/// Machine metadata and live state reported by a [`Backend`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackendMachine {
    pub network: NetworkPolicy,
    pub name: String,
    pub guest_os: GuestOs,
    /// Whether it is a headless Firecracker sandbox.
    pub sandbox: bool,
    pub state: MachineState,
    pub saved: bool,
    pub ready: bool,
    pub disk_bytes: u64,
}

/// Hypervisor and on-disk storage interface behind [`crate::BrokerEngine`].
///
/// Production code uses [`HostBackend`]; tests inject an in-memory backend so
/// lease semantics, preemption, priority queues, and disposable cleanup are
/// verified without starting real virtual machines.
pub trait Backend: Send + Sync {
    /// Whether this backend actively enforces `policy`. Claims requesting an
    /// unsupported network restriction are refused instead of silently falling
    /// back to unrestricted host NAT.
    fn supports_network_policy(&self, policy: &NetworkPolicy) -> bool {
        matches!(policy, NetworkPolicy::HostNat)
    }

    fn create_offline(&self, _name: &Name, _image: &Name) -> Result<()> {
        Err(crate::Error::Unsupported(
            "offline clones unavailable".into(),
        ))
    }

    fn start_offline(&self, _name: &Name, _project: Option<ProjectShare>) -> Result<MachineState> {
        Err(crate::Error::Unsupported("offline boot unavailable".into()))
    }

    /// Keep the returned descriptor only for the lifetime of the human driver.
    #[cfg(target_os = "macos")]
    fn grant_viewer(&self, _name: &Name, _ticket: &str) -> Result<std::os::fd::OwnedFd> {
        Err(crate::Error::Unsupported(
            "offline viewer unavailable".into(),
        ))
    }

    /// Run one exchange on a socket bound to this boot. The engine checks
    /// the lease again inside the callback, before sending any bytes.
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    fn with_offline_socket(
        &self,
        _name: &Name,
        _exchange: &dyn Fn(std::os::unix::net::UnixStream) -> Result<serde_json::Value>,
    ) -> Result<serde_json::Value> {
        Err(crate::Error::Unsupported(
            "offline guest control unavailable".into(),
        ))
    }

    fn list_machines(&self) -> Result<Vec<BackendMachine>>;
    fn list_images(&self) -> Result<Vec<ImageInfo>>;
    fn capacity(&self) -> Result<CapacityInfo>;
    fn create_from_image(&self, name: &Name, image: &Name) -> Result<()>;
    fn fork_machine(&self, source: &Name, name: &Name) -> Result<()>;
    /// An authoritative check for manual recovery, independent of list caches.
    fn confirm_stopped(&self, _name: &Name) -> Result<()> {
        Err(crate::Error::Unsupported(
            "cannot verify offline shutdown".into(),
        ))
    }

    fn delete_machine(&self, name: &Name) -> Result<()>;
    fn rename_machine(&self, name: &Name, new_name: &Name) -> Result<()> {
        let _ = (name, new_name);
        Err(crate::Error::Unsupported(
            "machines cannot be renamed".into(),
        ))
    }
    fn delete_image(&self, image: &Name) -> Result<()> {
        let _ = image;
        Err(crate::Error::Unsupported("images cannot be deleted".into()))
    }
    fn rename_image(&self, image: &Name, new_name: &Name) -> Result<()> {
        let _ = (image, new_name);
        Err(crate::Error::Unsupported("images cannot be renamed".into()))
    }
    fn save_image(&self, machine: &Name, image: &Name) -> Result<ImageInfo>;
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    /// An empty patch reads the persisted settings without writing them.
    fn configure(
        &self,
        _name: &Name,
        _patch: sheprd_machine_host::Patch,
    ) -> Result<sheprd_machine_host::Settings> {
        Err(crate::Error::Unsupported("VM settings unavailable".into()))
    }
    /// Allocation at the last boot, for a running or suspended guest.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn booted_settings(&self, name: &Name) -> Result<sheprd_machine_host::Settings> {
        self.configure(name, sheprd_machine_host::Patch::default())
    }
    fn start(&self, name: &Name) -> Result<MachineState>;
    fn suspend(&self, name: &Name) -> Result<MachineState>;
    fn stop(&self, name: &Name, force: bool) -> Result<MachineState>;
    fn agent_request(&self, name: &Name, request: &AgentRequest) -> Result<serde_json::Value>;
    /// Starts making Linux machine `install` on a worker of its own and
    /// returns at once; the worker reports through `install` as it goes.
    fn begin_linux_install(&self, install: Arc<Install>) -> Result<()> {
        let _ = install;
        Err(crate::Error::Unsupported(
            "this backend cannot make Linux machines".into(),
        ))
    }
    /// Starts putting Apple's newest macOS on machine `install`, as
    /// [`Self::begin_linux_install`] does.
    fn begin_macos_install(&self, install: Arc<Install>) -> Result<()> {
        let _ = install;
        Err(crate::Error::Unsupported(
            "macOS machines can only be made on a Mac with Apple silicon".into(),
        ))
    }
}
