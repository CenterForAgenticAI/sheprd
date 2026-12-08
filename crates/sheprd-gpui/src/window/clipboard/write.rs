//! Platform pasteboard writers for assets GPUI's clipboard trait omits:
//! file URLs on macOS/Linux (so pasting into Finder, Slack, or another chat
//! delivers the file itself) and image bytes on Linux (where GPUI only offers
//! text MIME types).

#[cfg(any(target_os = "macos", all(target_os = "linux", not(test))))]
use std::path::Path;

/// Publishes `path` as a copied file on macOS's pasteboard (`public.file-url`
/// plus its path as plain text fallback). Runs on the main thread (AppKit).
#[cfg(all(target_os = "macos", not(test)))]
pub(crate) fn write_file_macos(path: &Path) -> bool {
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
/// or `xclip` (X11). Blocking: call on a background executor.
#[cfg(all(target_os = "linux", not(test)))]
pub(crate) fn write_bytes_linux(mime: &str, bytes: &[u8]) -> bool {
    use std::io::Write as _;
    use std::process::{Command, Stdio};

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
        let Ok(mut child) = Command::new(program)
            .args(*args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        else {
            continue;
        };
        if let Some(mut stdin) = child.stdin.take()
            && stdin.write_all(bytes).is_ok()
        {
            drop(stdin);
            if child.wait().is_ok_and(|status| status.success()) {
                return true;
            }
        } else {
            let _ = child.kill();
            let _ = child.wait();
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
