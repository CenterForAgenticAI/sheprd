//! Keeping a quiet chat small: what the program frees goes back to the
//! system.
//!
//! glibc keeps freed memory in a pool per thread, and raises the size from
//! which it returns memory to twice the largest block it ever freed. One long
//! conversation sent to a few clients then costs tens of megabytes for as
//! long as the chat lives, which neither freeing nor trimming gives back.

/// Blocks from this size on are returned as soon as they are freed, and so
/// is that much unused memory at the end of a pool.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
const RETURNED: nix::libc::c_int = 256 * 1024;
/// Threads share this many pools: a chat has many threads, few of them busy.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
const POOLS: nix::libc::c_int = 2;

/// Bounds what the allocator keeps. Call it before starting threads: pools
/// that exist stay.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
#[allow(unsafe_code)]
pub(crate) fn bound() {
    use nix::libc::{M_ARENA_MAX, M_MMAP_THRESHOLD, M_TRIM_THRESHOLD, mallopt};
    // SAFETY: `mallopt` takes no pointer and only sets the allocator's own
    // limits. One it refuses keeps its default.
    unsafe {
        mallopt(M_MMAP_THRESHOLD, RETURNED);
        mallopt(M_TRIM_THRESHOLD, RETURNED);
        mallopt(M_ARENA_MAX, POOLS);
    }
}

/// Returns unused memory between blocks still in use. Walks every pool: call
/// it when idle, not between messages.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
#[allow(unsafe_code)]
pub(crate) fn release() {
    // SAFETY: `malloc_trim` takes no pointer, locks each pool it walks, and
    // only returns pages no allocation uses.
    unsafe {
        nix::libc::malloc_trim(0);
    }
}

/// Other allocators return memory by themselves or offer no such call.
#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
pub(crate) fn bound() {}

#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
pub(crate) fn release() {}
