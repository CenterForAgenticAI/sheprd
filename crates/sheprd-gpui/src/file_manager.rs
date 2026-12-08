//! Exact item reveal in the desktop file manager on Linux.
//!
//! Calls `org.freedesktop.FileManager1.ShowItems` over session D-Bus so
//! Nautilus, Dolphin, Thunar, and other Freedesktop file managers highlight
//! the exact file or folder (matching macOS `open -R`). Falls back to
//! `xdg-open` on the parent directory if D-Bus is unavailable, rejects the
//! call, or times out.

use std::path::Path;

/// Formats `path` as a `file://` URI for `org.freedesktop.FileManager1.ShowItems`.
/// Returns `None` for relative paths or paths that cannot be encoded as a file URI.
pub(crate) fn item_uri(path: &Path) -> Option<String> {
    url::Url::from_file_path(path).ok().map(String::from)
}

/// The directory `xdg-open` opens when `ShowItems` is unavailable: `path`
/// itself for a directory, or its parent directory for a file.
pub(crate) fn fallback_target(path: &Path) -> &Path {
    if path.is_dir() {
        path
    } else {
        path.parent().unwrap_or(path)
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use super::{fallback_target, item_uri};
    use oo7::zbus;
    #[cfg(feature = "moonframe")]
    use std::path::PathBuf;
    use std::{borrow::Cow, io, path::Path, time::Duration};

    const SERVICE: &str = "org.freedesktop.FileManager1";
    const OBJECT_PATH: &str = "/org/freedesktop/FileManager1";
    const DBUS_TIMEOUT: Duration = Duration::from_secs(2);

    #[derive(Debug, thiserror::Error)]
    enum ShowItemsError {
        #[error("path cannot be converted to a file URI")]
        InvalidUri,
        #[error("session D-Bus call failed")]
        Bus(#[from] zbus::Error),
    }

    async fn show_items(path: &Path) -> Result<(), ShowItemsError> {
        let absolute = if path.is_absolute() {
            Cow::Borrowed(path)
        } else if let Ok(cwd) = std::env::current_dir() {
            Cow::Owned(cwd.join(path))
        } else {
            Cow::Borrowed(path)
        };
        let uri = item_uri(&absolute).ok_or(ShowItemsError::InvalidUri)?;
        let connection = zbus::connection::Builder::session()?
            .method_timeout(DBUS_TIMEOUT)
            .build()
            .await?;
        connection
            .call_method(
                Some(SERVICE),
                OBJECT_PATH,
                Some(SERVICE),
                "ShowItems",
                &([uri.as_str()].as_slice(), ""),
            )
            .await?;
        Ok(())
    }

    /// Reveals `path` in the file manager via `org.freedesktop.FileManager1.ShowItems`,
    /// falling back to `xdg-open` on the containing directory. Must run off the UI thread.
    pub(crate) async fn reveal_async(path: &Path) -> io::Result<()> {
        match show_items(path).await {
            Ok(()) => Ok(()),
            Err(error) => {
                tracing::debug!(
                    ?error,
                    path = %path.display(),
                    "FileManager1.ShowItems failed; falling back to xdg-open"
                );
                let status = sheprd_client::new_command("xdg-open")
                    .arg(fallback_target(path))
                    .status()?;
                if !status.success() {
                    return Err(io::Error::other(format!("xdg-open exited with {status}")));
                }
                Ok(())
            }
        }
    }

    /// Reveals `path` on a detached background thread so callers without a GPUI
    /// executor (such as Moonframe's provider thread) never block on D-Bus.
    #[cfg(feature = "moonframe")]
    pub(crate) fn reveal_in_background(path: PathBuf) {
        let spawn = std::thread::Builder::new()
            .name("sheprd-reveal".into())
            .spawn(move || {
                if let Err(error) = futures_lite::future::block_on(reveal_async(&path)) {
                    tracing::warn!(
                        category = "details",
                        %error,
                        path = %path.display(),
                        "could not reveal path"
                    );
                }
            });
        if let Err(error) = spawn {
            tracing::warn!(
                category = "details",
                %error,
                "could not start file-manager reveal thread"
            );
        }
    }
}

#[cfg(target_os = "linux")]
pub(crate) use linux::reveal_async;
#[cfg(all(target_os = "linux", feature = "moonframe"))]
pub(crate) use linux::reveal_in_background;

#[cfg(test)]
mod tests;
