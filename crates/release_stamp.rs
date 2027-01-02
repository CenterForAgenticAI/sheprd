//! The release executable owns the version. A changed counter should only
//! invalidate the final link, even when several libraries need the value.

// SAFETY: Each participating executable includes this module exactly once.
// The private link contract in release_version.rs uses the same Rust target,
// toolchain and immutable &'static str. A missing or duplicate symbol fails
// the link. Passing the value at startup would leave pre-startup updater
// helpers without an identity and require mutable process-wide state.
#[allow(unsafe_code)]
#[unsafe(export_name = "__sheprd_release_version_v1")]
pub static VERSION: &str = env!("HERDR_RELEASE_VERSION");
