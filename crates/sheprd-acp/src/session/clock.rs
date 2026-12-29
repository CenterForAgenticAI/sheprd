//! The time the session stamps on what it keeps.

/// The wall clock in milliseconds since the Unix epoch, which clients on the
/// same machine count a running turn from.
pub(crate) fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| {
            u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
        })
}
