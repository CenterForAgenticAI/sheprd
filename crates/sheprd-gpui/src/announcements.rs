//! Messages the maintainer publishes for every Sheprd user at
//! `sheprd.org/announcements.json`, shown as a strip under every window's
//! title bar until closed (`window/sheprd_announcement.rs`). Not the
//! daemon's product announcement (`window/announcement.rs`), which a Herdr
//! daemon sends its own clients.
//!
//! A worker downloads the file and its signatures at start and every
//! [`EVERY`], and keeps it only when one of the relay list's signers
//! vouched for it (`sheprd_announcements`). Which message shows is decided
//! when drawing, so one that expires or starts while the app runs comes and
//! goes on time. Closing one keeps its id on disk, so it never comes back.
//! A failed download keeps what was shown and only logs.

mod error;
mod fetch;
#[cfg(test)]
mod tests;

pub use error::Error;
use gpui::{App, BorrowAppContext, Global, Task};
use sheprd_announcements::{Announcements as File, Client, Message, Platform};
use std::{path::PathBuf, time::Duration};

/// How often the file is downloaded again.
const EVERY: Duration = Duration::from_secs(60 * 60);
/// The closed ids, newest last.
const DISMISSED_FILE: &str = "announcements-dismissed.json";
/// The newest file's serial, so an older signed file is not taken again.
const SERIAL_FILE: &str = "announcements-serial.json";
/// Closed ids kept: far more than the file ever holds at once.
const MAX_DISMISSED: usize = 64;
/// The dismissed file's size limit: [`MAX_DISMISSED`] ids and their quotes.
const DISMISSED_MAX_BYTES: u64 = 8 * 1024;

#[derive(Default)]
pub(crate) struct Announcements {
    file: Option<File>,
    dismissed: Vec<String>,
    dismissed_path: Option<PathBuf>,
    /// The loop that downloads the file; dropping it stops the loop.
    _refresh: Option<Task<()>>,
}

impl Global for Announcements {}

impl Announcements {
    /// Starts downloading the file. The demo shows a fixed message and
    /// downloads nothing; native test modes install nothing, so no strip.
    pub(crate) fn install(cx: &mut App) {
        let state = crate::preferences::state_dir();
        let dismissed_path = state.as_ref().map(|dir| dir.join(DISMISSED_FILE));
        let dismissed = dismissed_path
            .as_deref()
            .map(read_dismissed)
            .unwrap_or_default();
        if crate::demo::active() {
            cx.set_global(Self {
                file: Some(demo_file()),
                ..Self::default()
            });
            return;
        }
        let serial_path = state.map(|dir| dir.join(SERIAL_FILE));
        let refresh = cx.spawn(async move |cx| {
            loop {
                let path = serial_path.clone();
                let fetched = cx
                    .background_executor()
                    .spawn(async move { fetch::fetch(path.as_deref()) })
                    .await;
                let kept = cx.update(|cx| {
                    let Some(store) = cx.try_global::<Self>() else {
                        return false;
                    };
                    let file = match fetched {
                        Ok(file) => Some(file),
                        Err(Error::Missing) => None,
                        Err(error) => {
                            tracing::warn!(%error, "Could not take Sheprd's announcements");
                            return true;
                        }
                    };
                    if store.file != file {
                        cx.update_global::<Self, _>(|store, _| store.file = file);
                        cx.refresh_windows();
                    }
                    true
                });
                if !kept {
                    break;
                }
                cx.background_executor().timer(EVERY).await;
            }
        });
        cx.set_global(Self {
            file: None,
            dismissed,
            dismissed_path,
            _refresh: Some(refresh),
        });
    }

    /// Holds `file` without downloading, closing ids into `dismissed_path`,
    /// for tests of what draws it.
    #[cfg(test)]
    pub(crate) fn hold(cx: &mut App, file: File, dismissed_path: Option<PathBuf>) {
        cx.set_global(Self {
            file: Some(file),
            dismissed_path,
            ..Self::default()
        });
    }

    /// The message to show now, if any; none before [`Self::install`].
    pub(crate) fn current(cx: &App) -> Option<Message> {
        let store = cx.try_global::<Self>()?;
        store.shown(crate::remote::public_relays::now())
    }

    fn shown(&self, now: u64) -> Option<Message> {
        let client = Client {
            platform: Platform::desktop()?,
            version: crate::constants::APP_VERSION,
        };
        self.file
            .as_ref()
            .filter(|file| now < file.expires)?
            .current(client, now, |id| {
                self.dismissed.iter().any(|closed| closed == id)
            })
            .cloned()
    }

    /// Hides `id` in every window at once and keeps it closed.
    pub(crate) fn dismiss(id: &str, cx: &mut App) {
        if cx.try_global::<Self>().is_none() {
            return;
        }
        let saved = cx.update_global::<Self, _>(|store, _| {
            store.close(id);
            store
                .dismissed_path
                .clone()
                .zip(Some(store.dismissed.clone()))
        });
        // Gone from every window in this frame; the disk follows.
        cx.refresh_windows();
        if let Some((path, ids)) = saved {
            cx.background_executor()
                .spawn(async move {
                    if let Err(error) = crate::state_file::write(&path, &ids) {
                        tracing::warn!(%error, "Could not keep the closed announcement");
                    }
                })
                .detach();
        }
    }

    fn close(&mut self, id: &str) {
        self.dismissed.retain(|closed| closed != id);
        self.dismissed.push(id.to_owned());
        let over = self.dismissed.len().saturating_sub(MAX_DISMISSED);
        self.dismissed.drain(..over);
    }
}

/// The ids closed before; a damaged file closes nothing.
fn read_dismissed(path: &std::path::Path) -> Vec<String> {
    crate::state_file::read(path, DISMISSED_MAX_BYTES)
        .inspect_err(|error| tracing::warn!(%error, "Could not read closed announcements"))
        .ok()
        .flatten()
        .and_then(|bytes| serde_json::from_slice::<Vec<String>>(&bytes).ok())
        .map(|mut ids| {
            let over = ids.len().saturating_sub(MAX_DISMISSED);
            ids.drain(..over);
            ids
        })
        .unwrap_or_default()
}

/// What the demo shows, so screenshots have a strip without the network.
fn demo_file() -> File {
    File {
        serial: 0,
        expires: u64::MAX,
        messages: vec![Message {
            id: "demo".into(),
            published: 0,
            expires: None,
            level: sheprd_announcements::Level::Info,
            title: "Sheprd 20261209.1 is out".into(),
            body:
                "Herdr 2 tabs now survive closing a workspace, and Windows updates install again."
                    .into(),
            link: Some(sheprd_announcements::Link {
                label: "Release notes".into(),
                url: "https://github.com/sheprd-labs/sheprd/releases".into(),
            }),
            platforms: None,
            min_version: None,
            max_version: None,
        }],
    }
}
