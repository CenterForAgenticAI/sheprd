use super::*;
use crate::web::tests::{get, post, send, state};
use axum::http::StatusCode;
use serde_json::json;
use std::fs;

#[tokio::test]
async fn both_routes_require_a_paired_device() {
    let dir = tempfile::tempdir().unwrap();
    let state = state(dir.path());
    for request in [get(URL), post(URL, json!({}))] {
        assert_eq!(send(&state, request).await.0, StatusCode::UNAUTHORIZED);
    }
    assert!(matches!(
        request(true, None).await,
        Err(crate::web::ApiError::HostSettings(Error::Demo))
    ));
}

fn edit(current: &Snapshot, key: &str, value: Scalar) -> Option<Edit> {
    Some(Edit {
        revision: current.revision.clone(),
        key: key.into(),
        value,
    })
}

#[test]
fn projection_and_edit_preserve_private_and_unrelated_settings() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("config-gpui.toml");
    let local = settings_files::overrides_path(&base);
    let original = "theme = '/private/theme'\n[chat]\nsleep_after = 45 # keep\n[chat.env]\nTOKEN = 'private'\n";
    fs::write(&local, original).unwrap();
    let current = access(&base, None).unwrap();
    let wire = serde_json::to_string(&current).unwrap();
    assert!(!wire.contains("private"));
    assert!(!wire.contains("TOKEN"));
    let change = || edit(&current, "chat.sleep_after", Scalar::Number(30));
    let saved = access(&base, change()).unwrap();
    assert_ne!(saved.revision, current.revision);
    assert_eq!(
        fs::read_to_string(&local).unwrap(),
        original.replace("45", "30")
    );
    assert!(matches!(access(&base, change()), Err(Error::Conflict)));
    assert!(!base.exists());
}

#[test]
fn rejects_unknown_keys_types_ranges_and_privileged_options() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("config-gpui.toml");
    let current = access(&base, None).unwrap();
    for (key, value) in [
        ("agent_checkpoints", Scalar::Toggle(false)),
        ("confirm_close_workspace", Scalar::Toggle(false)),
        ("remote.enabled", Scalar::Toggle(false)),
        ("chat.auto_accept", Scalar::Toggle(true)),
        ("chat.env.PATH", Scalar::Name("custom".into())),
        ("theme", Scalar::Name("/etc/passwd".into())),
        ("chat.sleep_after", Scalar::Number(-1)),
        ("chat.wrap_code", Scalar::Number(1)),
        ("chat.layout", Scalar::Toggle(true)),
    ] {
        assert!(matches!(
            access(&base, edit(&current, key, value)),
            Err(Error::Invalid)
        ));
    }
    assert!(!settings_files::overrides_path(&base).exists());
}

#[test]
fn fresh_install_and_inline_tables_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("config-gpui.toml");
    let local = settings_files::overrides_path(&base);
    let current = access(&base, None).unwrap();
    let mut keys = std::collections::HashSet::new();
    for f in &current.fields {
        assert!(keys.insert(f.key));
    }
    access(
        &base,
        edit(&current, "chat.wrap_code", Scalar::Toggle(true)),
    )
    .unwrap();
    assert!(
        fs::read_to_string(&local)
            .unwrap()
            .starts_with(settings_files::OVERRIDES_SEED)
    );
    fs::write(&local, "chat = { glide = true }\n").unwrap();
    let current = access(&base, None).unwrap();
    access(
        &base,
        edit(&current, "chat.layout", Scalar::Name("cards".into())),
    )
    .unwrap();
    let doc = fs::read_to_string(&local)
        .unwrap()
        .parse::<DocumentMut>()
        .unwrap();
    assert_eq!(doc["chat"]["glide"].as_bool(), Some(true));
    assert_eq!(doc["chat"]["layout"].as_str(), Some("cards"));
}

#[test]
fn invalid_or_oversized_files_are_left_alone() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("config-gpui.toml");
    fs::write(&base, "broken = private").unwrap();
    let Err(error) = access(&base, None) else {
        panic!("invalid TOML")
    };
    assert!(!error.to_string().contains("private"));
    assert!(matches!(error, Error::Parse(_)));
    fs::write(&base, " ".repeat(MAX_BYTES as usize + 1)).unwrap();
    assert!(matches!(access(&base, None), Err(Error::Size)));
}

#[test]
fn layout_presets_keep_legacy_spacing_and_the_desktop_loads_whole_font_sizes() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("config-gpui.toml");
    for layout in [
        "layout = { mode = 'compact', sidebar_gap = 8 }",
        "[layout]\nmode = 'compact'\nsidebar_gap = 8",
    ] {
        fs::write(&base, format!("{layout}\n[terminal]\nsize = 14.0\n")).unwrap();
        let current = access(&base, None).unwrap();
        let wire = serde_json::to_value(&current).unwrap();
        let fields = wire["fields"].as_array().unwrap();
        assert!(
            fields
                .iter()
                .any(|f| f["key"] == "layout" && f["value"] == "compact")
        );
        assert!(
            fields
                .iter()
                .any(|f| f["key"] == "terminal.size" && f["value"] == 14)
        );
        access(
            &base,
            edit(&current, "layout", Scalar::Name("normal".into())),
        )
        .unwrap();
        let text = fs::read_to_string(&base).unwrap();
        let doc = text.parse::<DocumentMut>().unwrap();
        assert_eq!(doc["layout"]["mode"].as_str(), Some("normal"));
        assert_eq!(doc["layout"]["sidebar_gap"].as_integer(), Some(8));
    }
}

#[test]
fn never_overwrite_an_unfinished_migration_or_write_a_managed_file() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("config-gpui.toml");
    let local = settings_files::overrides_path(&base);
    let managed = format!("{}\nshow_agents = true\n", settings_files::MANAGED_HEADER);
    fs::write(&base, &managed).unwrap();
    let current = access(&base, None).unwrap();
    access(&base, edit(&current, "show_agents", Scalar::Toggle(false))).unwrap();
    assert_eq!(fs::read_to_string(&base).unwrap(), managed);
    fs::write(&base, "show_agents = true\n").unwrap();
    assert!(matches!(access(&base, None), Err(Error::Migration)));
    assert!(
        fs::read_to_string(local)
            .unwrap()
            .contains("show_agents = false")
    );
}

#[test]
fn revision_cannot_move_between_files_even_when_the_text_matches() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("config-gpui.toml");
    let current = access(&base, None).unwrap();
    let change = || edit(&current, "show_agents", Scalar::Toggle(false));
    let other = dir.path().join("other.toml");
    assert!(matches!(access(&other, change()), Err(Error::Conflict)));
    let local = settings_files::overrides_path(&base);
    fs::write(&local, settings_files::OVERRIDES_SEED).unwrap();
    assert!(matches!(access(&base, change()), Err(Error::Conflict)));
    assert_eq!(
        fs::read_to_string(&local).unwrap(),
        settings_files::OVERRIDES_SEED
    );
}

#[cfg(unix)]
#[test]
fn linked_files_are_neither_read_nor_overwritten() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("config-gpui.toml");
    let local = settings_files::overrides_path(&base);
    let target = dir.path().join("other.toml");
    let text = "show_agents = true";
    fs::write(&local, text).unwrap();
    let current = access(&base, None).unwrap();
    fs::rename(&local, &target).unwrap();
    std::os::unix::fs::symlink(&target, &local).unwrap();
    let change = || edit(&current, "show_agents", Scalar::Toggle(false));
    assert!(matches!(access(&base, None), Err(Error::Unsafe)));
    assert!(matches!(access(&base, change()), Err(Error::Unsafe)));
    fs::remove_file(&local).unwrap();
    fs::hard_link(&target, &local).unwrap();
    assert!(matches!(access(&base, change()), Err(Error::Unsafe)));
    assert_eq!(fs::read_to_string(target).unwrap(), text);
}

#[test]
fn two_devices_racing_from_one_revision_cannot_both_save() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("config-gpui.toml");
    let current = access(&base, None).unwrap();
    let barrier = std::sync::Barrier::new(2);
    std::thread::scope(|scope| {
        let save = |key: &str| {
            barrier.wait();
            access(&base, edit(&current, key, Scalar::Toggle(false)))
        };
        let first = scope.spawn(move || save("show_agents"));
        let second = save("show_sidebar_search");
        let first = first.join().unwrap();
        assert!(matches!(
            (first, second),
            (Ok(_), Err(Error::Conflict)) | (Err(Error::Conflict), Ok(_))
        ));
    });
}
