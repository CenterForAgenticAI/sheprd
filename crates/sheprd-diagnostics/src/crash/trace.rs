//! A backtrace that can be read from a stripped release.

use std::backtrace::Backtrace;

/// This thread's backtrace, each frame with its address, and where this very
/// function was loaded: a release has no names to print, and
/// `scripts/release/symbolicate.py` finds them from the two and the symbols
/// the release workflow kept.
#[inline(never)]
pub(super) fn trace() -> String {
    format!(
        "trace at: {:#x}\n{:#}",
        trace as fn() -> String as usize,
        Backtrace::force_capture()
    )
}
