use super::{Data, Layouts, is_reserved_mod_name, slugify};
use serde_json::Value;
use std::{fs, path::Path};
use tempfile::{TempDir, tempdir};

fn make_tempdir() -> TempDir {
    match tempdir() {
        Ok(dir) => dir,
        Err(err) => panic!("failed to create tempdir: {err}"),
    }
}

fn as_array<'a>(value: &'a Value, field: &str) -> &'a [Value] {
    value[field]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_else(|| panic!("expected `{field}` array in {value:?}"))
}

#[test]
fn create_persists_valid_layout_and_publishes_it_in_snapshot() {
    let dir = make_tempdir();
    let mut provider = Layouts::in_dir(dir.path().to_path_buf());

    let create = Data::map([(
        "create",
        Data::map([
            ("name", "Deep Review".into()),
            ("description", "Top pipeline over chat with details".into()),
            ("icon", "layers".into()),
            ("left_mod", "settled_agents".into()),
            ("left_width", 360_f64.into()),
            ("top_mod", "pipeline".into()),
            ("top_height", 220_f64.into()),
            ("right_mod", "details".into()),
            ("right_width", 290_f64.into()),
            ("show_activity_bar", true.into()),
            ("show_status_bar", false.into()),
        ]),
    )]);
    assert!(provider.handle_message(&create));

    let snap = provider.snapshot();
    assert_eq!(snap["created_seq"], 1);
    assert_eq!(snap["last_created"], "custom:deep-review");
    assert!(as_array(&snap, "errors").is_empty());
    let layouts = as_array(&snap, "layouts");
    assert_eq!(layouts.len(), 1);
    assert_eq!(layouts[0]["id"], "custom:deep-review");
    assert_eq!(layouts[0]["name"], "Deep Review");
    assert_eq!(layouts[0]["custom"], true);
    assert_eq!(layouts[0]["left"]["mod"], "settled_agents");
    assert_eq!(layouts[0]["left"]["width"], 360);
    assert_eq!(layouts[0]["top"]["mod"], "pipeline");
    assert_eq!(layouts[0]["top"]["height"], 220);
    assert_eq!(layouts[0]["right"]["mod"], "details");
    assert_eq!(layouts[0]["show_status_bar"], false);

    // A fresh provider instance discovers the persisted JSON file on disk.
    let reloaded = Layouts::in_dir(dir.path().to_path_buf()).snapshot();
    assert_eq!(as_array(&reloaded, "layouts").len(), 1);
    assert_eq!(reloaded["layouts"][0]["id"], "custom:deep-review");
}

#[test]
fn duplicate_names_get_unique_slugs_and_delete_removes_only_json() {
    let dir = make_tempdir();
    let mut provider = Layouts::in_dir(dir.path().to_path_buf());
    for _ in 0..2 {
        provider.handle_message(&Data::map([(
            "create",
            Data::map([("name", "Ops Deck".into()), ("left_mod", "war_room".into())]),
        )]));
    }
    let snap = provider.snapshot();
    let ids: Vec<&str> = as_array(&snap, "layouts")
        .iter()
        .filter_map(|v| v["id"].as_str())
        .collect();
    assert_eq!(ids, vec!["custom:ops-deck", "custom:ops-deck-2"]);

    // Delete the second one
    provider.handle_message(&Data::map([("delete", "ops-deck-2".into())]));
    let snap = provider.snapshot();
    let ids: Vec<&str> = as_array(&snap, "layouts")
        .iter()
        .filter_map(|v| v["id"].as_str())
        .collect();
    assert_eq!(ids, vec!["custom:ops-deck"]);
}

#[test]
fn discovers_user_mods_and_scaffolds_custom_mod_layout() {
    let dir = make_tempdir();
    let custom_mod_dir = dir.path().join("mods").join("my_radar");
    assert!(fs::create_dir_all(&custom_mod_dir).is_ok());
    assert!(fs::write(custom_mod_dir.join("main.luau"), "return mod {}\n").is_ok());

    let mut provider = Layouts::in_dir(dir.path().to_path_buf());
    let snap = provider.snapshot();
    assert_eq!(snap["user_mods"], serde_json::json!(["my_radar"]));

    // User layout referencing discovered user mod succeeds
    provider.handle_message(&Data::map([(
        "create",
        Data::map([
            ("name", "Radar Studio".into()),
            ("left_mod", "my_radar".into()),
        ]),
    )]));
    let snap = provider.snapshot();
    assert!(as_array(&snap, "errors").is_empty());
    assert_eq!(snap["layouts"][0]["left"]["mod"], "my_radar");

    // Scaffolding a fresh mod writes `<config>/sheprd/mods/<mod>/main.luau`
    provider.handle_message(&Data::map([(
        "create",
        Data::map([
            ("name", "Scratch Board".into()),
            ("scaffold_mod", true.into()),
        ]),
    )]));
    assert!(
        dir.path()
            .join("mods")
            .join("scratch_board")
            .join("main.luau")
            .is_file()
    );
}

#[test]
fn rejects_path_traversal_unknown_mods_and_malformed_json() {
    let dir = make_tempdir();
    let layouts_dir = dir.path().join("layouts");
    assert!(fs::create_dir_all(&layouts_dir).is_ok());
    assert!(fs::write(layouts_dir.join("broken.json"), "{not json").is_ok());
    assert!(
        fs::write(
            layouts_dir.join("badmod.json"),
            r#"{"name":"Bad","left":{"mod":"nonexistent_mod"}}"#,
        )
        .is_ok()
    );

    let mut provider = Layouts::in_dir(dir.path().to_path_buf());
    let snap = provider.snapshot();
    assert_eq!(as_array(&snap, "layouts").len(), 0);
    assert_eq!(as_array(&snap, "errors").len(), 2);

    // Reject path traversal on delete
    provider.handle_message(&Data::map([("delete", "../escape".into())]));
    let snap = provider.snapshot();
    assert!(
        snap["errors"][0]
            .as_str()
            .is_some_and(|text| text.contains("Invalid custom layout"))
    );
}

#[test]
fn saves_and_reloads_rearranged_split_tree_layouts() {
    let dir = make_tempdir();
    let mut provider = Layouts::in_dir(dir.path().to_path_buf());
    let tree = Data::map([
        ("id", "s1".into()),
        ("kind", "row".into()),
        (
            "a",
            Data::map([("id", "body".into()), ("kind", "leaf".into())]),
        ),
        (
            "b",
            Data::map([
                ("id", "s2".into()),
                ("kind", "column".into()),
                (
                    "a",
                    Data::map([
                        ("id", "settled_agents".into()),
                        ("kind", "leaf".into()),
                        ("size", 320_f64.into()),
                    ]),
                ),
                (
                    "b",
                    Data::map([
                        ("id", "details".into()),
                        ("kind", "leaf".into()),
                        ("size", 5000_f64.into()),
                    ]),
                ),
            ]),
        ),
    ]);
    provider.handle_message(&Data::map([(
        "create",
        Data::map([("name", "Right Rail".into()), ("tree", tree)]),
    )]));
    let snap = provider.snapshot();
    assert!(as_array(&snap, "errors").is_empty());
    assert_eq!(snap["last_created"], "custom:right-rail");
    let layout = &snap["layouts"][0];
    assert_eq!(layout["tree"]["kind"], "row");
    assert_eq!(layout["tree"]["a"]["id"], "body");
    assert_eq!(layout["tree"]["b"]["a"]["size"], 320);
    assert_eq!(layout["tree"]["b"]["b"]["id"], "details");
    assert_eq!(layout["tree"]["b"]["b"]["size"], 1200);
    assert!(
        layout["origin"]
            .as_str()
            .is_some_and(|text| text.contains("settled_agents"))
    );

    // Reloading from disk preserves the exact split tree including pane size hints.
    let reloaded = Layouts::in_dir(dir.path().to_path_buf()).snapshot();
    assert_eq!(reloaded["layouts"][0]["tree"], layout["tree"]);

    // Reject non-mountable composite preset `three_pane` as a tree leaf.
    let bad_tree = Data::map([
        ("id", "root".into()),
        ("kind", "row".into()),
        (
            "a",
            Data::map([("id", "three_pane".into()), ("kind", "leaf".into())]),
        ),
        (
            "b",
            Data::map([("id", "body".into()), ("kind", "leaf".into())]),
        ),
    ]);
    provider.handle_message(&Data::map([(
        "create",
        Data::map([("name", "Bad Tree".into()), ("tree", bad_tree)]),
    )]));
    let after_bad = provider.snapshot();
    assert!(
        after_bad["errors"][0]
            .as_str()
            .is_some_and(|text| text.contains("three_pane"))
    );
}

#[test]
fn scaffold_rejects_builtin_and_bundled_mod_names() {
    let dir = make_tempdir();
    let mut provider = Layouts::in_dir(dir.path().to_path_buf());

    for reserved in [
        "Body",
        "Agents",
        "Worktrees",
        "Header",
        "Move Cue",
        "Status",
    ] {
        provider.handle_message(&Data::map([(
            "create",
            Data::map([("name", reserved.into()), ("scaffold_mod", true.into())]),
        )]));
        let snap = provider.snapshot();
        assert!(
            snap["errors"][0]
                .as_str()
                .is_some_and(|text| text.contains("reserved")),
            "expected reserved error for `{reserved}`, got: {:?}",
            snap["errors"]
        );
        let slug = slugify(reserved);
        let mod_name = slug.replace('-', "_");
        assert!(
            !dir.path()
                .join("mods")
                .join(&mod_name)
                .join("main.luau")
                .exists(),
            "scaffold must not create override for `{mod_name}`"
        );
        assert!(
            !dir.path()
                .join("layouts")
                .join(format!("{slug}.json"))
                .exists(),
            "failed scaffold must not write layout `{slug}.json`"
        );
    }

    // Every bundled mod directory in moonframe/app/mods must be reserved against shadowing.
    let bundled_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("moonframe/app/mods");
    let entries = fs::read_dir(&bundled_dir).unwrap_or_else(|e| panic!("read_dir failed: {e}"));
    for entry in entries.flatten() {
        if entry.path().is_dir() {
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                continue;
            };
            assert!(
                is_reserved_mod_name(name),
                "bundled mod `{name}` must be listed in BUILTIN_MODS or RESERVED_MOD_NAMES"
            );
        }
    }
}
