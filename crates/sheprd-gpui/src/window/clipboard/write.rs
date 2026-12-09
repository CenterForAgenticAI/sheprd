//! Platform pasteboard writers and ordering coordinator for assets GPUI's
//! clipboard trait omits: file URLs on macOS/Linux (so pasting into Finder,
//! Slack, or another chat delivers the file itself) and image bytes on Linux
//! (where GPUI only offers text MIME types).
//!
//! Because Linux clipboard helpers (`wl-copy` / `xclip`) run off the UI thread
//! while GPUI clipboard writes run synchronously on the UI thread, all writes
//! share a monotonic generation counter and a serialized Linux worker lock:
//! stale external writes are skipped before spawning, and any GPUI write made
//! while an older external helper was already in flight is re-applied once the
//! helper finishes so the user's newest copy always wins.

use gpui::{App, ClipboardItem};
#[cfg(any(target_os = "macos", all(target_os = "linux", not(test))))]
use std::path::Path;
use std::sync::{Mutex, PoisonError};

/// Outcome of an ordered external clipboard write.
#[cfg(all(target_os = "linux", not(test)))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WriteOutcome {
    /// The helper wrote the asset and remained the newest clipboard action.
    Written,
    /// A newer clipboard action superseded this write before or during execution.
    Superseded,
    /// The helper was unavailable, timed out, or exited with an error.
    Failed,
}

#[derive(Default)]
struct State {
    generation: u64,
    in_flight: usize,
    latest_gpui: Option<(u64, ClipboardItem)>,
}

/// Pure ordering state machine for synchronous GPUI writes and asynchronous
/// external clipboard helpers.
#[derive(Default)]
struct Coordinator {
    state: Mutex<State>,
}

impl Coordinator {
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Records a synchronous GPUI clipboard write. If an older external write is
    /// currently in flight, retains the item so it can be re-applied once all
    /// in-flight external helpers finish.
    fn record_gpui(&self, item: &ClipboardItem) -> u64 {
        let mut state = self.lock();
        state.generation += 1;
        let generation = state.generation;
        if state.in_flight > 0 {
            state.latest_gpui = Some((generation, item.clone()));
        } else {
            state.latest_gpui = None;
        }
        generation
    }

    /// Reserves a ticket for an asynchronous external clipboard write.
    #[cfg(any(target_os = "linux", test))]
    fn begin_external(&self) -> u64 {
        let mut state = self.lock();
        state.generation += 1;
        state.in_flight += 1;
        state.latest_gpui = None;
        state.generation
    }

    /// Whether `ticket` is still the newest clipboard action.
    #[cfg(any(target_os = "linux", test))]
    fn is_current(&self, ticket: u64) -> bool {
        self.lock().generation == ticket
    }

    /// Completes an external write for `ticket`, returning whether it was still
    /// current and any newer GPUI item that must now be re-applied once no
    /// external helpers remain in flight.
    #[cfg(any(target_os = "linux", test))]
    fn finish_external(&self, ticket: u64) -> (bool, Option<ClipboardItem>) {
        let mut state = self.lock();
        state.in_flight = state.in_flight.saturating_sub(1);
        let current = state.generation == ticket;
        let replay = if state.in_flight == 0 {
            state
                .latest_gpui
                .take()
                .filter(|(generation, _)| *generation == state.generation)
                .map(|(_, item)| item)
        } else {
            None
        };
        (current, replay)
    }
}

static COORDINATOR: Coordinator = Coordinator {
    state: Mutex::new(State {
        generation: 0,
        in_flight: 0,
        latest_gpui: None,
    }),
};

#[cfg(all(target_os = "linux", not(test)))]
static LINUX_WRITE_LOCK: Mutex<()> = Mutex::new(());

/// Writes `item` through GPUI and records it in the clipboard ordering
/// coordinator so an older in-flight Linux asset copy cannot overwrite it.
pub(crate) fn write_item(item: ClipboardItem, cx: &mut App) {
    let _ = COORDINATOR.record_gpui(&item);
    cx.write_to_clipboard(item);
}

/// Reserves a ticket for a synchronous non-GPUI pasteboard write (macOS file
/// copy) so ordering remains consistent with GPUI writes.
#[cfg(all(target_os = "macos", not(test)))]
pub(crate) fn begin_sync_write() {
    let mut state = COORDINATOR.lock();
    state.generation += 1;
    state.latest_gpui = None;
}

/// Runs `write` on the serialized Linux clipboard worker, skipping stale jobs,
/// re-applying any newer GPUI write if one raced while `write` was running,
/// and reporting the accurate [`WriteOutcome`].
#[cfg(all(target_os = "linux", not(test)))]
pub(crate) fn write_linux_ordered(
    cx: &mut App,
    write: impl FnOnce() -> bool + Send + 'static,
    done: impl FnOnce(WriteOutcome, &mut App) + 'static,
) {
    let ticket = COORDINATOR.begin_external();
    let job = cx.background_executor().spawn(async move {
        let _guard = LINUX_WRITE_LOCK
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if !COORDINATOR.is_current(ticket) {
            return WriteOutcome::Superseded;
        }
        if write() {
            WriteOutcome::Written
        } else {
            WriteOutcome::Failed
        }
    });
    cx.spawn(async move |cx| {
        let raw = job.await;
        let _ = cx.update(|cx| {
            let (current, replay) = COORDINATOR.finish_external(ticket);
            if let Some(item) = replay {
                cx.write_to_clipboard(item);
            }
            let outcome = if !current {
                WriteOutcome::Superseded
            } else {
                raw
            };
            done(outcome, cx);
        });
    })
    .detach();
}

/// Publishes `path` as a copied file on macOS's pasteboard (`public.file-url`
/// plus its path as plain text fallback). Runs on the main thread (AppKit).
#[cfg(all(target_os = "macos", not(test)))]
pub(crate) fn write_file_macos(path: &Path) -> bool {
    begin_sync_write();
    let board = objc2_app_kit::NSPasteboard::generalPasteboard();
    write_file_to_pasteboard(&board, path)
}

#[cfg(target_os = "macos")]
pub(super) fn write_file_to_pasteboard(
    pasteboard: &objc2_app_kit::NSPasteboard,
    path: &Path,
) -> bool {
    use objc2::runtime::ProtocolObject;
    use objc2_app_kit::{NSPasteboardItem, NSPasteboardWriting};
    use objc2_foundation::{NSArray, NSData, NSString, NSURL};

    objc2::rc::autoreleasepool(|_| {
        let Some(url) = NSURL::from_file_path(path) else {
            return false;
        };
        let Some(url_string) = url.absoluteString() else {
            return false;
        };
        let item = NSPasteboardItem::new();
        let file_url_type = NSString::from_str("public.file-url");
        if !item.setString_forType(&url_string, &file_url_type) {
            return false;
        }
        let plain_type = NSString::from_str("public.utf8-plain-text");
        let fallback = path.to_string_lossy();
        let _ = item.setData_forType(&NSData::with_bytes(fallback.as_bytes()), &plain_type);
        let writing = ProtocolObject::<dyn NSPasteboardWriting>::from_retained(item);
        pasteboard.clearContents();
        pasteboard.writeObjects(&NSArray::from_retained_slice(&[writing]))
    })
}

/// Writes raw bytes of `mime` to the Linux clipboard using `wl-copy` (Wayland)
/// or `xclip` (X11), with a bounded deadline so a wedged display server never
/// stalls the worker. Blocking: call on a background executor.
#[cfg(all(target_os = "linux", not(test)))]
pub(crate) fn write_bytes_linux(mime: &str, bytes: &[u8]) -> bool {
    use std::{
        io::Write as _,
        process::Stdio,
        time::{Duration, Instant},
    };

    const TIMEOUT: Duration = Duration::from_secs(3);

    let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty());
    let x11 = std::env::var_os("DISPLAY").is_some_and(|v| !v.is_empty());
    let candidates: &[(&str, &[&str])] = match (wayland, x11) {
        (true, true) => &[
            ("wl-copy", &["--type", mime]),
            ("xclip", &["-selection", "clipboard", "-t", mime, "-i"]),
        ],
        (true, false) => &[("wl-copy", &["--type", mime])],
        (false, true) => &[("xclip", &["-selection", "clipboard", "-t", mime, "-i"])],
        (false, false) => return false,
    };
    for (program, args) in candidates {
        let Ok(mut child) = sheprd_client::new_command(program)
            .args(*args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        else {
            continue;
        };
        let wrote = child
            .stdin
            .take()
            .is_some_and(|mut stdin| stdin.write_all(bytes).is_ok());
        if !wrote {
            let _ = child.kill();
            let _ = child.wait();
            continue;
        }
        let deadline = Instant::now() + TIMEOUT;
        loop {
            match child.try_wait() {
                Ok(Some(status)) => {
                    if status.success() {
                        return true;
                    }
                    break;
                }
                Ok(None) if Instant::now() >= deadline => {
                    let _ = child.kill();
                    let _ = child.wait();
                    break;
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(5)),
                Err(_) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    break;
                }
            }
        }
    }
    false
}

/// Publishes `path` as a `text/uri-list` file copy on Linux.
#[cfg(all(target_os = "linux", not(test)))]
pub(crate) fn write_file_linux(path: &Path) -> bool {
    let Ok(url) = url::Url::from_file_path(path) else {
        return false;
    };
    let payload = format!("{url}\r\n");
    write_bytes_linux("text/uri-list", payload.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newer_gpui_write_replays_after_in_flight_external_copy_finishes() {
        let coordinator = Coordinator::default();
        let asset = coordinator.begin_external();
        assert!(coordinator.is_current(asset));

        let text_item = ClipboardItem::new_string("newer text".into()); // i18n: data
        coordinator.record_gpui(&text_item);
        assert!(!coordinator.is_current(asset));

        let (current, replay) = coordinator.finish_external(asset);
        assert!(!current);
        assert_eq!(
            replay.and_then(|item| item.text()).as_deref(),
            Some("newer text")
        );
    }

    #[test]
    fn newer_asset_copy_supersedes_older_asset_and_clears_earlier_gpui_replay() {
        let coordinator = Coordinator::default();
        let first = coordinator.begin_external();
        coordinator.record_gpui(&ClipboardItem::new_string("middle text".into())); // i18n: data
        let second = coordinator.begin_external();

        assert!(!coordinator.is_current(first));
        assert!(coordinator.is_current(second));

        let (first_current, first_replay) = coordinator.finish_external(first);
        assert!(!first_current);
        assert!(first_replay.is_none());

        let (second_current, second_replay) = coordinator.finish_external(second);
        assert!(second_current);
        assert!(second_replay.is_none());
    }

    #[test]
    fn replay_waits_until_all_in_flight_external_writes_drain() {
        let coordinator = Coordinator::default();
        let first = coordinator.begin_external();
        let second = coordinator.begin_external();
        coordinator.record_gpui(&ClipboardItem::new_string("final text".into())); // i18n: data

        let (first_current, first_replay) = coordinator.finish_external(first);
        assert!(!first_current);
        assert!(
            first_replay.is_none(),
            "do not replay while another external write is still running"
        );

        let (second_current, second_replay) = coordinator.finish_external(second);
        assert!(!second_current);
        assert_eq!(
            second_replay.and_then(|item| item.text()).as_deref(),
            Some("final text")
        );
    }
}
