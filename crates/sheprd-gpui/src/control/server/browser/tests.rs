#![allow(clippy::unwrap_used)]
use super::*;
use crate::control::protocol::Request;

mod holders;
mod remote_origin;
mod scoped_notes;

#[test]
fn pasted_notes_keep_line_breaks_and_lose_other_controls() {
    assert_eq!(
        pastable("Picked: B\n\t- note\u{1b}[201~ls\r\u{202e}x"),
        "Picked: B\n\t- note[201~lsx"
    );
}

#[cfg(not(any(target_os = "macos", windows)))]
#[gpui::test]
fn local_page_opens_in_system_browser_over_loopback(cx: &mut gpui::TestAppContext) {
    let dir = tempfile::Builder::new()
        .prefix("sheprd-open-local-")
        .tempdir()
        .unwrap();
    let site = dir.path().join("site");
    std::fs::create_dir_all(&site).unwrap();
    let page = site.join("index.html");
    std::fs::write(&page, "<!doctype html><h1>hello</h1>").unwrap();
    let path = page.canonicalize().unwrap();

    let request = BrowserOpen {
        page: Page::File(path.to_string_lossy().into_owned()),
        caller: Caller {
            pane_id: Some("p1".into()),
            daemon_socket: Some("/tmp/test.sock".into()),
            ..Default::default()
        },
        focus: false,
        placement: Placement::Tab,
    };
    let response = cx.update(|cx| open_browser(&request, cx));
    assert_eq!(
        response,
        Response::Opened {
            opened_in: OpenedIn::SystemBrowser,
            workspace_id: None,
            placement: Placement::Tab,
        }
    );
    let port = cx.update(|cx| cx.global::<crate::browser::loopback::Loopback>().port());
    assert!(port.is_some());
}

#[cfg(target_os = "linux")]
#[gpui::test]
fn a_page_that_signs_in_never_goes_to_the_system_browser(cx: &mut gpui::TestAppContext) {
    let _wayland = crate::browser::linux::set_embedded_for_test(false);
    for focus in [true, false] {
        let request = BrowserOpen {
            page: Page::Url(WebUrl::signing_in("http://127.0.0.1:4100/", "token=secret")),
            caller: Caller {
                pane_id: Some("p1".into()),
                daemon_socket: Some("/tmp/test.sock".into()),
                ..Default::default()
            },
            focus,
            placement: Placement::Tab,
        };
        let response = cx.update(|cx| open_browser(&request, cx));
        assert!(matches!(
            response,
            Response::Error { code: ErrorCode::Unsupported, ref message, .. }
                if !message.contains("secret")
        ));
    }
}

#[gpui::test]
fn local_page_recipient_resolves_default_session_and_isolates_remote_core(
    cx: &mut gpui::TestAppContext,
) {
    cx.update(|cx| {
        // Default Herdr 1 session: HERDR_PANE_ID is set without HERDR_SOCKET_PATH.
        let default_herdr = Caller {
            pane_id: Some("p7".into()),
            daemon_socket: None,
            ..Default::default()
        };
        let recipient = local_page_recipient(&default_herdr, cx).unwrap();
        assert_eq!(recipient.pane_id, "p7");

        // Remote Herdr 2 caller without a driving tab never falls back to local scope.
        let remote_core = Caller {
            pane_id: Some("core@studio:t1".into()),
            daemon_socket: Some("/tmp/local.sock".into()),
            ..Default::default()
        };
        assert_eq!(local_page_recipient(&remote_core, cx), None);

        // Outside Herdr: no recipient linked (confirmation card offers Copy).
        assert_eq!(local_page_recipient(&Caller::default(), cx), None);
    });
}

#[cfg(target_os = "linux")]
#[gpui::test]
fn linux_runtime_embedded_flag_switches_between_tabs_and_system_browser(
    cx: &mut gpui::TestAppContext,
) {
    use crate::sidebar::layout_tests::{fixture_window, snapshot};
    use std::sync::Arc;

    let window = cx.add_window(|window, cx| {
        let mut view = fixture_window(window, cx);
        let mut shown = snapshot(40);
        shown.focused_workspace_id = Some("w0".into());
        shown.focused_tab_id = Some("t0".into());
        view.live.snapshot = Some(Arc::new(shown));
        view
    });
    let dir = tempfile::Builder::new()
        .prefix("sheprd-x11-open-")
        .tempdir()
        .unwrap();
    let site = dir.path().join("site");
    std::fs::create_dir_all(&site).unwrap();
    let page = site.join("index.html");
    std::fs::write(&page, "<!doctype html><h1>x11</h1>").unwrap();
    let path = page.canonicalize().unwrap();
    let request = BrowserOpen {
        page: Page::File(path.to_string_lossy().into_owned()),
        caller: Caller {
            workspace_id: Some("w0".into()),
            window: Some(window.window_id().as_u64()),
            ..Default::default()
        },
        focus: true,
        placement: Placement::Beside,
    };

    // Wayland fallback: status reports `browser_tabs: false`, local pages go over loopback.
    {
        let _wayland = crate::browser::linux::set_embedded_for_test(false);
        let status = cx.update(|cx| super::super::app::status(&Caller::default(), cx));
        assert!(matches!(
            status,
            Response::Status(status) if !status.browser_tabs
        ));
        let response = cx.update(|cx| open_browser(&request, cx));
        assert_eq!(
            response,
            Response::Opened {
                opened_in: OpenedIn::SystemBrowser,
                workspace_id: None,
                placement: Placement::Tab,
            }
        );
    }

    // X11 / XWayland: status reports `browser_tabs: true`, local pages open in an embedded tab.
    {
        let _x11 = crate::browser::linux::set_embedded_for_test(true);
        let status = cx.update(|cx| super::super::app::status(&Caller::default(), cx));
        assert!(matches!(
            status,
            Response::Status(status) if status.browser_tabs
        ));
        let response = cx.update(|cx| open_browser(&request, cx));
        assert_eq!(
            response,
            Response::Opened {
                opened_in: OpenedIn::Tab,
                workspace_id: Some("w0".into()),
                placement: Placement::Beside,
            }
        );
    }
}
