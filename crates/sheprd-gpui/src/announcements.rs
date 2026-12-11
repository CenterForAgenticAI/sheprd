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
//! goes on time. Closing one keeps its place on disk ([`Closed`]), so
//! neither it nor an older one ever comes back.
//! A failed download keeps what was shown and only logs.

mod error;
mod fetch;
#[cfg(test)]
mod tests;

pub use error::Error;
use gpui::{App, BorrowAppContext, Global, Task};
use sheprd_announcements::{Announcements as File, Client, Closed, Message, Platform};
use std::{path::PathBuf, time::Duration};

/// How often the file is downloaded again.
const EVERY: Duration = Duration::from_secs(60 * 60);
/// The newest closed message's place.
const CLOSED_FILE: &str = "announcements-closed.json";
/// The newest file's serial, so an older signed file is not taken again.
const SERIAL_FILE: &str = "announcements-serial.json";
/// The closed file's size limit: one id and a number, with room to spare.
const CLOSED_MAX_BYTES: u64 = 1024;

#[derive(Default)]
pub(crate) struct Announcements {
    file: Option<File>,
    closed: Option<Closed>,
    closed_path: Option<PathBuf>,
    /// The message whose whole text shows, rather than one line.
    expanded: Option<String>,
    /// The loop that downloads the file; dropping it stops the loop.
    _refresh: Option<Task<()>>,
}

impl Global for Announcements {}

impl Announcements {
    /// Starts downloading the file. The demo shows a fixed message and
    /// downloads nothing; native test modes install nothing, so no strip.
    pub(crate) fn install(cx: &mut App) {
        let state = crate::preferences::state_dir();
        let closed_path = state.as_ref().map(|dir| dir.join(CLOSED_FILE));
        let closed = closed_path.as_deref().and_then(read_closed);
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
            closed,
            closed_path,
            expanded: None,
            _refresh: Some(refresh),
        });
    }

    /// Holds `file` without downloading, keeping what is closed in
    /// `closed_path`, for tests of what draws it.
    #[cfg(test)]
    pub(crate) fn hold(cx: &mut App, file: File, closed_path: Option<PathBuf>) {
        cx.set_global(Self {
            file: Some(file),
            closed_path,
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
            .current(client, now, self.closed.as_ref())
            .cloned()
    }

    /// Whether `id`'s whole text shows, rather than one line.
    pub(crate) fn expanded(id: &str, cx: &App) -> bool {
        cx.try_global::<Self>()
            .and_then(|store| store.expanded.as_deref())
            .is_some_and(|expanded| expanded == id)
    }

    /// Shows all of `id`'s text in every window, or one line again.
    pub(crate) fn toggle_expanded(id: &str, cx: &mut App) {
        if cx.try_global::<Self>().is_none() {
            return;
        }
        cx.update_global::<Self, _>(|store, _| {
            store.expanded = match store.expanded.take() {
                Some(expanded) if expanded == id => None,
                _ => Some(id.to_owned()),
            };
        });
        cx.refresh_windows();
    }

    /// Hides `message` in every window at once and keeps it, and every
    /// older message, closed.
    pub(crate) fn dismiss(message: &Message, cx: &mut App) {
        if cx.try_global::<Self>().is_none() {
            return;
        }
        let saved = cx.update_global::<Self, _>(|store, _| {
            store.close(message);
            store.closed_path.clone().zip(store.closed.clone())
        });
        // Gone from every window in this frame; the disk follows.
        cx.refresh_windows();
        if let Some((path, closed)) = saved {
            cx.background_executor()
                .spawn(async move {
                    if let Err(error) = crate::state_file::write(&path, &closed) {
                        tracing::warn!(%error, "Could not keep the closed announcement");
                    }
                })
                .detach();
        }
    }

    /// Keeps the newer of what was closed and `message`'s place.
    fn close(&mut self, message: &Message) {
        let closed = message.closed();
        if self.closed.as_ref().is_none_or(|kept| closed > *kept) {
            self.closed = Some(closed);
        }
    }
}

/// The place closed before; a damaged file closes nothing.
fn read_closed(path: &std::path::Path) -> Option<Closed> {
    crate::state_file::read(path, CLOSED_MAX_BYTES)
        .inspect_err(|error| tracing::warn!(%error, "Could not read closed announcements"))
        .ok()
        .flatten()
        .and_then(|bytes| serde_json::from_slice::<Closed>(&bytes).ok())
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
