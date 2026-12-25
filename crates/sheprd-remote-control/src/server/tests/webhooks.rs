//! `--webhooks` takes webhooks through the first relay; `--hooks-socket`
//! names the automation daemon's socket when it is not where it keeps it.

use super::{options::USAGE, *};

#[test]
fn webhooks_are_off_unless_asked_for_and_the_socket_can_be_named() {
    let off = serve(&["serve", "--state-dir", "/s"]);
    assert!(!off.webhooks);
    assert_eq!(off.hooks_socket, None);
    let on = serve(&[
        "serve",
        "--state-dir",
        "/s",
        "--webhooks",
        "--hooks-socket",
        "/run/hooks.sock",
    ]);
    assert!(on.webhooks);
    assert!(!on.web_share, "webhooks do not put the web app on the web");
    assert_eq!(
        on.hooks_socket.as_deref(),
        Some(std::path::Path::new("/run/hooks.sock"))
    );
    assert!(USAGE.contains("--webhooks") && USAGE.contains("--hooks-socket PATH"));
}
