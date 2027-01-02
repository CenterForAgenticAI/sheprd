//! `SheprdHostSharing.app`, which shares this Mac itself with agents its owner
//! allows. It asks for macOS permissions and issues keys in its own window;
//! Sheprd only finds and opens it.

use super::{ControlResult, open_menubar_bundle};
use std::path::{Path, PathBuf};

/// The app in this bundle's `Contents/Helpers`, given Sheprd's executable.
pub(crate) fn bundled_from(exe: &Path) -> Option<PathBuf> {
    let app = exe
        .parent()?
        .parent()?
        .join("Helpers/SheprdHostSharing.app");
    app.is_dir().then_some(app)
}

/// Opens its window, or brings it to the front. Must run off the UI thread.
pub(crate) fn open(app: &Path) -> ControlResult<()> {
    open_menubar_bundle(app, false)
}
