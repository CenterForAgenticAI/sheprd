//! Which backend new terminals use when none is chosen, and
//! `herdr_2_scrollback`: how many lines of output each Herdr 2 terminal
//! keeps in the app to scroll back through. The app emulates herdr-core's
//! terminals itself, so this is the app's to bound, as Herdr 1 bounds its own.
use super::TerminalBackend;
use sheprd_backend::SavedBackend;
use std::ops::RangeInclusive;

/// The backend for new terminals when none is chosen. The App Store build
/// cannot start herdr-core, so it keeps Herdr 1.
pub(super) const DEFAULT_BACKEND: TerminalBackend = if cfg!(feature = "mas") {
    TerminalBackend::Herdr
} else {
    TerminalBackend::Core
};

/// The backend `configured` asks for, else the default, as for one this
/// build cannot run.
pub(super) fn backend(configured: Option<SavedBackend>) -> TerminalBackend {
    configured
        .and_then(SavedBackend::choice)
        .filter(|backend| backend.available(cfg!(feature = "tmux")))
        .unwrap_or(DEFAULT_BACKEND)
}

/// Lines kept when the config names none.
pub(crate) const HERDR_2_SCROLLBACK: usize = 10_000;
/// The fewest and most lines a config may ask for; one outside is clamped.
pub(crate) const HERDR_2_SCROLLBACK_RANGE: RangeInclusive<usize> = 1_000..=100_000;

/// The lines `configured` asks for, within bounds.
pub(crate) fn scrollback(configured: Option<usize>) -> usize {
    configured.map_or(HERDR_2_SCROLLBACK, |lines| {
        lines.clamp(
            *HERDR_2_SCROLLBACK_RANGE.start(),
            *HERDR_2_SCROLLBACK_RANGE.end(),
        )
    })
}
