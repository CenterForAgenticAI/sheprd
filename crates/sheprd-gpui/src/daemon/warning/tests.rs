use super::*;

mod en_xa;
mod repair_command;

#[test]
fn local_peer_warning_identifies_the_directory_and_quotes_the_remedy() {
    let warning = LocalPeerWarning::new(
        UntrustedEndpoint::DirectoryPermissions,
        "/home/test/it's herdr/herdr-client.sock".into(),
    );
    let notice = warning.notice(std::time::Instant::now());
    assert_eq!(notice.title, "Local Git and PR details unavailable");
    assert_eq!(
        notice.body.as_deref(),
        Some(
            "The daemon socket directory must be owned by your user and not world-writable. Check ownership and remove world-write access, then reconnect the GUI.\nchmod -- o-w '/home/test/it'\\''s herdr'"
        )
    );
    assert!(notice.is_local_feedback());
    assert!(notice.pane_id.is_none());

    let socket = LocalPeerWarning::new(
        UntrustedEndpoint::SocketPermissions,
        "/home/test/herdr/herdr-client.sock".into(),
    );
    assert!(
        socket
            .body()
            .contains("chmod -- go-w '/home/test/herdr/herdr-client.sock'")
    );
}

#[test]
fn local_peer_warning_never_suggests_a_sanitized_or_truncated_command() {
    for directory in [
        "bad\npath".into(),
        "x".repeat(201),
        "'".repeat(100),
        "bad\u{202e}path".into(),
    ] {
        let warning = LocalPeerWarning::new(
            UntrustedEndpoint::DirectoryPermissions,
            PathBuf::from("/tmp")
                .join(directory)
                .join("herdr-client.sock"),
        );
        assert!(!warning.body().contains("chmod"));
        assert!(warning.body().contains("remove world-write access"));
    }
}

/// #1251: a daemon an earlier run of the app started runs its panes without
/// the app's privacy access; the notice says why and how to restart it.
#[cfg(target_os = "macos")]
#[test]
fn privacy_access_warning_names_the_cause_and_the_restart() {
    let notice = LocalPeerWarning::privacy_access(None).notice(std::time::Instant::now());
    assert_eq!(notice.title, "Panes may lack privacy access");
    assert!(notice.is_local_feedback());
    let body = notice.body.unwrap_or_default();
    assert!(body.contains("earlier run of Sheprd"), "{body}");
    assert!(
        body.contains("ends the programs running in its panes"),
        "{body}"
    );
    // Named, so a pane's own HERDR_SOCKET_PATH cannot redirect it.
    assert!(
        body.ends_with("\nherdr --session 'default' server stop"),
        "{body}"
    );
}

/// The command stops the affected session's server, not the default one's.
#[cfg(target_os = "macos")]
#[test]
fn privacy_access_warning_stops_the_affected_session() {
    let body = LocalPeerWarning::privacy_access(Some("it's work")).body();
    assert!(
        body.ends_with("\nherdr --session 'it'\\''s work' server stop"),
        "{body}"
    );
    // A name a notice would sanitize is never turned into a command.
    for name in ["bad\nname".to_owned(), "x".repeat(201)] {
        let body = LocalPeerWarning::privacy_access(Some(&name)).body();
        assert!(!body.contains("herdr --session"), "{body}");
        assert!(body.contains("stop this session's Herdr server"), "{body}");
    }
}
