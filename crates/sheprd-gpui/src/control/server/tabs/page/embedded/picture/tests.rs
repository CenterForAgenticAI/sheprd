#![allow(clippy::unwrap_used)]
use super::*;

#[test]
fn screenshots_name_absolute_printable_files() {
    assert_eq!(
        screenshot_path("/tmp/page.png"),
        Some(PathBuf::from("/tmp/page.png"))
    );
    for invalid in ["", "page.png", "/tmp/pa\nge.png", "/"] {
        assert!(screenshot_path(invalid).is_none(), "{invalid:?}");
    }
}

#[test]
fn a_capture_replaces_the_file_with_a_png() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("page.png");
    std::fs::write(&path, b"old").unwrap();
    save_png(&PageCapture::test_valid(4, 3), &path).unwrap();
    let saved = image::open(&path).unwrap();
    assert_eq!((saved.width(), saved.height()), (4, 3));
    // Nothing but the picture is left in the folder.
    assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 1);
    assert!(matches!(
        save_png(&PageCapture::test_invalid(), &path),
        Err(crate::Error::ScreenshotImage)
    ));
    let missing = folder.path().join("missing").join("page.png");
    let error = save_png(&PageCapture::test_valid(1, 1), &missing).unwrap_err();
    assert!(matches!(&error, crate::Error::ScreenshotWrite { path, .. } if *path == missing));
    assert!(std::error::Error::source(&error).is_some());
}

#[cfg(target_os = "linux")]
#[gpui::test]
fn wayland_screenshot_returns_unsupported_and_x11_validates_request(cx: &mut gpui::TestAppContext) {
    use crate::browser::{Location, Scope, Store, WebUrl};
    use crate::control::protocol::{Call, Request, tabs::TabOp};

    let address = socket::test_address();
    let server = socket::Server::bind(&address.path).unwrap();
    let send = |id: u64, path: &str| {
        let request = Request::Tab(Call {
            caller: Caller::default(),
            op: TabOp::Screenshot {
                id,
                path: path.to_owned(),
            },
        });
        let socket_path = server.path().to_owned();
        let waiting = std::thread::spawn(move || socket::call(&socket_path, &request));
        let incoming = server.next().unwrap();
        (incoming, waiting)
    };

    cx.update(|cx| {
        let scope = Scope::local(Path::new("/tmp/herdr.sock"));
        let page = Store::update(cx, |store| {
            let url = WebUrl::try_from("https://a.test/").unwrap();
            store.open(scope, "w_1", Some(Location::Web { url }), None)
        })
        .unwrap();
        let id = u64::from(page);
        let mut watches = Watches::default();

        // Wayland (embedded = false) cleanly returns ErrorCode::Unsupported.
        {
            let _wayland = crate::browser::linux::set_embedded_for_test(false);
            let (incoming, waiting) = send(id, "/tmp/page.png");
            screenshot(
                Caller::default(),
                id,
                "/tmp/page.png".into(),
                incoming,
                &mut watches,
                cx,
            );
            assert!(matches!(
                waiting.join().unwrap().unwrap(),
                Response::Error {
                    code: ErrorCode::Unsupported,
                    ..
                }
            ));
        }

        // X11 (embedded = true) passes the unsupported gate and validates path / window.
        {
            let _x11 = crate::browser::linux::set_embedded_for_test(true);
            let (incoming, waiting) = send(id, "relative.png");
            screenshot(
                Caller::default(),
                id,
                "relative.png".into(),
                incoming,
                &mut watches,
                cx,
            );
            assert!(matches!(
                waiting.join().unwrap().unwrap(),
                Response::Error {
                    code: ErrorCode::InvalidRequest,
                    ..
                }
            ));

            let (incoming, waiting) = send(id, "/tmp/page.png");
            screenshot(
                Caller::default(),
                id,
                "/tmp/page.png".into(),
                incoming,
                &mut watches,
                cx,
            );
            assert!(matches!(
                waiting.join().unwrap().unwrap(),
                Response::Error {
                    code: ErrorCode::NotFound,
                    ..
                }
            ));
        }
    });
}
