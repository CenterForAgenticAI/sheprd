//! Compiled into libraries used by the release executables. Keep the changing
//! value out of their compiler inputs. See release_stamp.rs for the definition.

// SAFETY: The release workflow builds all consumers with the same compiler
// and target. The unique symbol is an immutable reference to a string literal
// provided by the final executable, valid for the lifetime of the process.
#[allow(unsafe_code)]
unsafe extern "Rust" {
    #[link_name = "__sheprd_release_version_v1"]
    pub safe static VERSION: &'static str;
}
