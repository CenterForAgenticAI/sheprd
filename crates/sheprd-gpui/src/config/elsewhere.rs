//! Another host's settings files, standing in for this computer's while one
//! closure runs. Settings edits a host through a private copy of its files
//! (`settings_window::host`), and every reader and writer of a settings file
//! asks [`Config::path`] or [`daemon_config_path`], so both name the copy
//! there. Per thread, so work running beside it keeps this computer's files.
//!
//! [`Config::path`]: super::Config::path
//! [`daemon_config_path`]: super::daemon_config_path

use std::{cell::RefCell, path::PathBuf};

/// Where a host's two settings files are copied to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Files {
    /// Sheprd's managed `config-gpui.toml`; the overrides sit beside it.
    pub(crate) sheprd: PathBuf,
    /// Herdr's `config.toml`.
    pub(crate) herdr: PathBuf,
}

thread_local! {
    static CURRENT: RefCell<Option<Files>> = const { RefCell::new(None) };
}

/// Puts back what was set before, also when the closure panics.
struct Restore(Option<Files>);

impl Drop for Restore {
    fn drop(&mut self) {
        let previous = self.0.take();
        CURRENT.with(|current| *current.borrow_mut() = previous);
    }
}

impl Files {
    /// Runs `work` with these files as the settings files.
    pub(crate) fn with<T>(&self, work: impl FnOnce() -> T) -> T {
        let previous = CURRENT.with(|current| current.borrow_mut().replace(self.clone()));
        let _restore = Restore(previous);
        work()
    }
}

pub(super) fn sheprd() -> Option<PathBuf> {
    CURRENT.with(|current| current.borrow().as_ref().map(|files| files.sheprd.clone()))
}

pub(super) fn herdr() -> Option<PathBuf> {
    CURRENT.with(|current| current.borrow().as_ref().map(|files| files.herdr.clone()))
}

/// Whether this thread is working on another host's files, whose settings
/// must not pick up what this computer's desktop or home adds to its own.
pub(crate) fn active() -> bool {
    CURRENT.with(|current| current.borrow().is_some())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::super::{Config, daemon_config_path};
    use super::*;

    #[test]
    fn only_the_closure_sees_the_other_files() {
        let own = Config::path().unwrap();
        let files = Files {
            sheprd: "/copy/app/config-gpui.toml".into(),
            herdr: "/copy/daemon/config.toml".into(),
        };
        files.with(|| {
            assert_eq!(Config::path().unwrap(), files.sheprd);
            assert_eq!(
                Config::local_path().unwrap(),
                PathBuf::from("/copy/app/config-gpui.local.toml")
            );
            assert_eq!(daemon_config_path(|_| None), files.herdr);
            let elsewhere = std::thread::spawn(|| Config::path().unwrap());
            assert_eq!(elsewhere.join().unwrap(), own);
        });
        assert_eq!(Config::path().unwrap(), own);
    }
}
