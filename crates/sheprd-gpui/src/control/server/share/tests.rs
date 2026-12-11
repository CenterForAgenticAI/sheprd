use super::*;
use crate::control::protocol::share::ShareCatalog;
use std::time::Duration;

const PNG_HEADER: &[u8] = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR";
const JPEG_HEADER: &[u8] = &[0xff, 0xd8, 0xff, 0xe0, 0x00, 0x10];
const GIF_HEADER: &[u8] = b"GIF89a\x01\x00\x01\x00";
const WEBP_HEADER: &[u8] = b"RIFF\x24\x00\x00\x00WEBP";

#[test]
fn image_magic_recognizes_supported_formats_only() {
    assert!(is_image_magic(PNG_HEADER));
    assert!(is_image_magic(JPEG_HEADER));
    assert!(is_image_magic(GIF_HEADER));
    assert!(is_image_magic(WEBP_HEADER));
    assert!(!is_image_magic(b""));
    assert!(!is_image_magic(b"<?xml version=\"1.0\"?>"));
    assert!(!is_image_magic(b"RIFF\x00\x00\x00\x00WAVE"));
    assert!(!is_image_magic(b"%PDF-1.7"));
}

#[test]
fn validate_request_enforces_bounds_and_image_checks() {
    let dir = tempfile::tempdir().expect("tempdir");
    let png = dir.path().join("shot.png");
    std::fs::write(&png, PNG_HEADER).expect("write png");
    let bad = dir.path().join("notes.txt");
    std::fs::write(&bad, b"not an image").expect("write txt");

    let base_target = DispatchTarget::ExistingChat {
        host_id: "local".into(),
        pane_id: "p1".into(),
    };

    // Empty prompt and no attachments is rejected.
    let empty = DispatchRequest {
        target: base_target.clone(),
        prompt: "   ".into(),
        attachments: vec![],
        focus: true,
    };
    assert!(validate_request(&empty).is_err());

    // Valid image with empty prompt is accepted.
    let img_only = DispatchRequest {
        target: base_target.clone(),
        prompt: String::new(),
        attachments: vec![png.to_string_lossy().into_owned()],
        focus: true,
    };
    assert!(validate_request(&img_only).is_ok());

    // Relative path is rejected.
    let relative = DispatchRequest {
        target: base_target.clone(),
        prompt: "hi".into(),
        attachments: vec!["relative/shot.png".into()],
        focus: true,
    };
    assert!(validate_request(&relative).is_err());

    // Non-image magic bytes are rejected.
    let wrong_magic = DispatchRequest {
        target: base_target.clone(),
        prompt: "hi".into(),
        attachments: vec![bad.to_string_lossy().into_owned()],
        focus: true,
    };
    assert!(validate_request(&wrong_magic).is_err());

    // More than MAX_SHARE_ATTACHMENTS is rejected.
    let too_many = DispatchRequest {
        target: base_target.clone(),
        prompt: "hi".into(),
        attachments: vec![png.to_string_lossy().into_owned(); MAX_SHARE_ATTACHMENTS + 1],
        focus: true,
    };
    assert!(validate_request(&too_many).is_err());

    // Overlong prompt is rejected.
    let too_long = DispatchRequest {
        target: base_target,
        prompt: "a".repeat(MAX_SHARE_PROMPT + 1),
        attachments: vec![],
        focus: true,
    };
    assert!(validate_request(&too_long).is_err());
}

#[test]
fn build_carry_settings_handles_modern_and_legacy_modes_and_ignores_blanks() {
    let modern = build_carry_settings(
        Agent::Claude,
        Some("claude-opus-4-6".into()),
        Some("model".into()),
        Some("high".into()),
        Some("effort".into()),
        Some("plan".into()),
        Some("mode".into()),
        true,
    );
    assert_eq!(modern.agent, "claude");
    assert!(modern.auto_accept);
    assert_eq!(modern.mode, None);
    assert_eq!(modern.options.len(), 3);
    assert_eq!(modern.options[0].id, "model");
    assert_eq!(modern.options[1].id, "effort");
    assert_eq!(modern.options[2].id, "mode");

    let legacy = build_carry_settings(
        Agent::Codex,
        Some(String::new()),
        None,
        None,
        None,
        Some("full-access".into()),
        None,
        false,
    );
    assert_eq!(legacy.agent, "codex");
    assert!(!legacy.auto_accept);
    assert_eq!(legacy.mode.as_deref(), Some("full-access"));
    assert!(legacy.options.is_empty());
}

#[test]
fn persist_catalog_writes_private_atomic_file_and_reads_inbox() {
    let dir = tempfile::tempdir().expect("tempdir");
    let catalog = ShareCatalog {
        selected_host_id: Some("local".into()),
        default_agent: Some("claude".into()),
        updated_ms: 42,
        ..ShareCatalog::default()
    };
    catalog::persist_catalog_in(dir.path(), &catalog);
    let saved = dir.path().join(catalog::CATALOG_FILE);
    let raw = std::fs::read(&saved).expect("read catalog");
    let decoded: ShareCatalog = serde_json::from_slice(&raw).expect("decode catalog");
    assert_eq!(decoded, catalog);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(&saved)
            .expect("meta")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
    }

    // Inbox claims valid JSON into inflight/, quarantines malformed JSON into failed/,
    // removes delivered jobs only on completion, preserves failed jobs in failed/, and
    // recovers leftover inflight/ files after restart.
    let inbox = dir.path().join(catalog::INBOX_DIR);
    std::fs::create_dir_all(&inbox).expect("mkdir inbox");
    let valid_req = DispatchRequest {
        target: DispatchTarget::ExistingChat {
            host_id: "local".into(),
            pane_id: "p1".into(),
        },
        prompt: "Fix spacing".into(),
        attachments: vec![],
        focus: true,
    };
    let fail_req = DispatchRequest {
        target: DispatchTarget::ExistingChat {
            host_id: "local".into(),
            pane_id: "p2".into(),
        },
        prompt: "Will fail".into(),
        attachments: vec![],
        focus: true,
    };
    std::fs::write(
        inbox.join("001-valid.json"),
        serde_json::to_vec(&valid_req).expect("encode"),
    )
    .expect("write valid");
    std::fs::write(inbox.join("002-bad.json"), b"{not json").expect("write bad");
    std::fs::write(
        inbox.join("003-fail.json"),
        serde_json::to_vec(&fail_req).expect("encode fail"),
    )
    .expect("write fail");
    std::fs::write(inbox.join("ignore.txt"), b"keep").expect("write txt");

    let claimed = inbox::claim_inbox_files(&inbox);
    assert_eq!(claimed.len(), 2);
    assert_eq!(claimed[0].request, valid_req);
    assert_eq!(claimed[1].request, fail_req);
    // Valid files are staged in inflight/, malformed file is preserved in failed/.
    assert!(claimed[0].inflight_path.exists());
    assert!(claimed[1].inflight_path.exists());
    assert!(inbox.join(inbox::FAILED_DIR).join("002-bad.json").exists());
    assert!(inbox.join("ignore.txt").exists());

    // Delivery success removes the inflight file; failure moves it to failed/.
    inbox::complete_delivered(&claimed[0].inflight_path);
    assert!(!claimed[0].inflight_path.exists());
    let quarantined = inbox::quarantine_failed(&claimed[1].inflight_path).expect("quarantine");
    assert!(quarantined.exists());
    assert!(!claimed[1].inflight_path.exists());

    // Simulate a crash leaving a file in inflight/ and verify recovery moves it back.
    let crashed = inbox.join(inbox::INFLIGHT_DIR).join("004-crash.json");
    std::fs::write(&crashed, serde_json::to_vec(&valid_req).expect("encode")).expect("write");
    inbox::recover_inflight(&inbox);
    assert!(!crashed.exists());
    assert!(inbox.join("004-crash.json").exists());
}

#[test]
fn prune_stale_uploads_removes_only_expired_files() {
    let dir = tempfile::tempdir().expect("tempdir");
    let file = dir.path().join("fresh.png");
    std::fs::write(&file, PNG_HEADER).expect("write");
    // Fresh file survives a 1-hour max_age, gets pruned under zero max_age.
    catalog::prune_stale_uploads_in(dir.path(), Duration::from_secs(3600));
    assert!(file.exists());
    catalog::prune_stale_uploads_in(dir.path(), Duration::ZERO);
    assert!(!file.exists());
}

#[test]
fn worktree_labels_resolve_saved_local_and_wsl_entries_and_skip_remote() {
    let dir = tempfile::tempdir().expect("tempdir");
    let local_key =
        sheprd_remote_control::app::labels::worktree_key("", "/src/sheprd").expect("local key");
    let wsl_key = sheprd_remote_control::app::labels::worktree_key("Ubuntu", "/home/me/app")
        .expect("wsl key");
    let saved = std::collections::BTreeMap::from([
        (local_key, vec!["urgent".to_owned(), "ios".to_owned()]),
        (wsl_key, vec!["linux".to_owned()]),
    ]);
    std::fs::write(
        sheprd_remote_control::app::labels::file(dir.path()),
        serde_json::to_vec(&saved).expect("encode"),
    )
    .expect("write");

    let loaded = sheprd_remote_control::app::labels::load(dir.path());
    assert_eq!(
        catalog::labels_for_worktree(&ConnectTarget::Local, "/src/sheprd", &loaded),
        vec!["urgent", "ios"]
    );
    assert_eq!(
        catalog::labels_for_worktree(
            &ConnectTarget::Wsl {
                distro: "Ubuntu".into(),
                session: "default".into(),
            },
            "/home/me/app",
            &loaded
        ),
        vec!["linux"]
    );
    assert!(
        catalog::labels_for_worktree(
            &ConnectTarget::Ssh {
                target: "box".into(),
                session: "default".into(),
            },
            "/src/sheprd",
            &loaded
        )
        .is_empty()
    );
}
