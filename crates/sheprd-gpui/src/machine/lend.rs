//! Whether this computer lends its virtual machines to the user's other
//! computers, and how many VMs it really runs.
//!
//! On macOS, Virtualization.framework allows two macOS VMs at once whoever
//! runs them, so other programs' VMs (such as Tart CI runners) share those two
//! slots. On Linux KVM, capacity is driven by host memory headroom (no 2-VM
//! cap), while external `qemu-system-*` processes are still counted so lending
//! never overcommits the host.
//!
//! Everything here reads processes or the disk, so it runs off the main
//! thread.

use crate::control::protocol::tabs::{Lending, MachineCapacity};
use std::ffi::OsStr;
#[cfg(target_os = "macos")]
use std::path::PathBuf;

/// The process Virtualization.framework runs for each VM on macOS.
#[cfg(target_os = "macos")]
const VM_PROCESS: &str = "com.apple.Virtualization.VirtualMachine";

/// QEMU system emulator executables counted as VMs on Linux.
#[cfg(target_os = "linux")]
const LINUX_VM_PROCESSES: &[&str] = &["qemu-system-x86_64", "qemu-system-aarch64", "qemu-kvm"];

/// What the computer runs and keeps, read once.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Survey {
    /// Every VM running, Sheprd's included.
    pub(crate) vms: u32,
    /// Whether Tart keeps VMs, running or not (macOS only).
    pub(crate) tart: bool,
}

impl Survey {
    /// Reads the running VM processes and (on macOS) Tart's folder.
    pub(crate) fn read() -> Self {
        Self {
            vms: running_vms(),
            tart: tart_keeps_vms(),
        }
    }

    /// The slots in use, given the `sheprd` slots Sheprd's own machines and
    /// installer take. A VM Sheprd starts shows as a process a moment after
    /// it counts it, so the larger of the two counts wins.
    pub(crate) fn capacity(self, sheprd: u32) -> MachineCapacity {
        let others = self.vms.saturating_sub(sheprd);
        #[cfg(target_os = "linux")]
        {
            let limit =
                super::Limits::host_kvm_slot_limit(super::settings::configured_max_active());
            MachineCapacity::with_limit(sheprd, others, limit)
        }
        #[cfg(not(target_os = "linux"))]
        {
            MachineCapacity::with_others(sheprd, others)
        }
    }

    /// Capacity against an explicit slot `limit` (e.g. from `[machine] max_active`).
    #[allow(dead_code)]
    #[cfg(any(target_os = "linux", test))]
    pub(crate) fn capacity_with_limit(self, sheprd: u32, limit: u32) -> MachineCapacity {
        MachineCapacity::with_limit(sheprd, self.vms.saturating_sub(sheprd), limit)
    }

    /// Whether this computer lends, with lending switched `on` in its settings.
    pub(crate) fn lending(self, on: bool, sheprd: u32) -> Lending {
        let others = self.capacity(sheprd).others;
        if self.tart {
            Lending::Tart
        } else if others > 0 {
            Lending::OtherVms { count: others }
        } else if !on {
            Lending::Off
        } else {
            Lending::Lends
        }
    }
}

fn running_vms() -> u32 {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
    let mut system = System::new();
    // `ProcessRefreshKind::nothing()` still includes Linux tasks (threads) by
    // default; disable task enumeration and filter out threads so each QEMU VM
    // process is counted once rather than once per vCPU/worker thread.
    system.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing()
            .without_tasks()
            .with_exe(UpdateKind::Always),
    );
    let count = system
        .processes()
        .values()
        .filter(|process| {
            process.thread_kind().is_none()
                && process
                    .exe()
                    .and_then(|exe| exe.file_name())
                    .is_some_and(is_vm_process_name)
        })
        .count();
    u32::try_from(count).unwrap_or(u32::MAX)
}

fn is_vm_process_name(name: &OsStr) -> bool {
    #[cfg(target_os = "macos")]
    {
        name == OsStr::new(VM_PROCESS)
    }
    #[cfg(target_os = "linux")]
    {
        LINUX_VM_PROCESSES
            .iter()
            .any(|candidate| name == OsStr::new(candidate))
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        let _ = name;
        false
    }
}

/// Where Tart keeps its VMs: `TART_HOME`, else `~/.tart`.
#[cfg(target_os = "macos")]
fn tart_home() -> Option<PathBuf> {
    std::env::var_os("TART_HOME")
        .map(PathBuf::from)
        .or_else(|| sheprd_client::local_path::home_dir().map(|home| home.join(".tart")))
}

fn tart_keeps_vms() -> bool {
    #[cfg(target_os = "macos")]
    {
        tart_home().is_some_and(|home| keeps_vms(&home.join("vms")))
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}

/// Whether `folder` holds a VM: any entry that is not hidden.
#[cfg(any(target_os = "macos", test))]
fn keeps_vms(folder: &std::path::Path) -> bool {
    std::fs::read_dir(folder).is_ok_and(|entries| {
        entries
            .flatten()
            .any(|entry| !entry.file_name().to_string_lossy().starts_with('.'))
    })
}

#[cfg(test)]
mod tests;
