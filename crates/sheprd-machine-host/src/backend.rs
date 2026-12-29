//! Host hypervisor pieces that need no app: Virtualization.framework
//! configuration on macOS, and QEMU/KVM and Firecracker processes on Linux.

#[cfg(target_os = "macos")]
pub mod apple;
#[cfg(target_os = "linux")]
mod child;
#[cfg(target_os = "linux")]
pub mod firecracker;
#[cfg(target_os = "linux")]
pub mod kvm;
#[cfg(target_os = "macos")]
#[path = "backend/firecracker/tools.rs"]
mod sandbox_tools;
