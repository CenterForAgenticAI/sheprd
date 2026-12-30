use super::*;

fn own(id: &str, name: &str) -> RoleBrief {
    RoleBrief {
        role: Role {
            id: id.into(),
            name: name.into(),
            icon: RoleIcon::Star,
            color: RoleColor::Slate,
        },
        instructions: "Write docs.\n\n---\n\nKeep them short.".into(),
        model: Some("fable".into()),
        modes: vec!["plan".into(), "read-only".into()],
    }
}

#[test]
fn every_built_in_role_is_valid_and_looks_like_no_other() {
    let roles = builtins();
    assert_eq!(roles.len(), BUILTINS.len());
    for (index, kept) in roles.iter().enumerate() {
        let role = &kept.brief.role;
        assert_ne!(role.icon, RoleIcon::Other);
        assert_ne!(role.color, RoleColor::Other);
        assert!(roles[index + 1..].iter().all(|other| {
            other.brief.role.icon != role.icon && other.brief.role.color != role.color
        }));
    }
}

#[test]
fn a_saved_role_reads_back_the_same() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path().join("roles");
    let brief = own("writer", "Writer");
    save(&dir, &brief).unwrap();
    let kept = list(&dir).get("writer").cloned().unwrap();
    assert_eq!(kept.brief, brief);
    assert!(kept.edited && !kept.builtin);
    remove(&dir, "writer").unwrap();
    assert_eq!(list(&dir).get("writer"), None);
}

#[test]
fn an_edited_built_in_keeps_its_place_and_can_be_reset() {
    let dir = tempfile::tempdir().unwrap();
    let shipped = list(dir.path());
    let mut brief = shipped.roles[1].brief.clone();
    brief.instructions = "Only look at tests.".into();
    save(dir.path(), &brief).unwrap();
    let edited = list(dir.path());
    assert_eq!(edited.roles[1].brief, brief);
    assert!(edited.roles[1].edited && edited.roles[1].builtin);
    remove(dir.path(), &brief.role.id).unwrap();
    assert_eq!(list(dir.path()), shipped);
    // Resetting one never edited is no failure.
    remove(dir.path(), &brief.role.id).unwrap();
}

#[test]
fn a_file_that_is_no_role_is_named_and_hides_no_other() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("reviewer.md"), "no settings").unwrap();
    fs::write(dir.path().join("Bad Id.md"), "---\nname: A\n---\nb").unwrap();
    fs::write(dir.path().join("notes.txt"), "not a role").unwrap();
    fs::write(
        dir.path().join("big.md"),
        format!("---\nname: Big\n---\n{}", "a".repeat(MAX_FILE as usize)),
    )
    .unwrap();
    let roles = list(dir.path());
    assert_eq!(roles.broken, ["Bad Id.md", "big.md", "reviewer.md"]);
    assert_eq!(roles.roles, builtins());
}

#[test]
fn names_cannot_leave_the_directory_or_break_the_settings() {
    let dir = tempfile::tempdir().unwrap();
    for (id, name) in [("../x", "X"), ("x", "a\nmodel: b"), ("x", " ")] {
        assert!(matches!(
            save(dir.path(), &own(id, name)),
            Err(Error::Invalid)
        ));
    }
    assert!(matches!(remove(dir.path(), "../x"), Err(Error::Invalid)));
}

#[test]
fn creating_from_a_stale_draft_keeps_existing_files_and_reserves_none() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let draft = own("writer", "Writer");
    let original = own("writer", "Earlier writer");
    save(dir, &original).unwrap();
    fs::write(dir.join("writer-2.md"), "unfinished").unwrap();
    create(dir, &draft).unwrap();
    create(dir, &own("new", "None")).unwrap();
    let roles = list(dir);
    assert_eq!(roles.get("writer").unwrap().brief, original);
    assert_eq!(
        roles.get("writer-3").unwrap().brief,
        own("writer-3", "Writer")
    );
    assert_eq!(roles.broken, ["writer-2.md"]);
    assert_eq!(roles.get("none-2").unwrap().brief, own("none-2", "None"));
}

#[test]
fn a_new_role_gets_an_id_of_its_own() {
    let roles = Roles {
        roles: builtins(),
        broken: vec!["docs.md".into()],
    };
    assert_eq!(roles.new_id("Release notes!"), "release-notes");
    assert_eq!(roles.new_id("Reviewer"), "reviewer-2");
    assert_eq!(roles.new_id("docs"), "docs-2");
    assert_eq!(roles.new_id("レビュー"), "role");
    assert!(sheprd_chat_protocol::is_role_id(
        &roles.new_id(&"long ".repeat(40))
    ));
}

#[test]
fn a_role_is_found_by_id_or_name() {
    let roles = list(Path::new("/nonexistent"));
    for wanted in ["security-auditor", " security Auditor "] {
        assert_eq!(
            roles.find(wanted).unwrap().brief.role.id,
            "security-auditor"
        );
    }
    assert_eq!(roles.find("nobody"), None);
}

#[test]
fn concurrent_creations_each_keep_their_own_instructions() {
    let dir = tempfile::tempdir().unwrap();
    let barrier = std::sync::Barrier::new(4);
    std::thread::scope(|scope| {
        let (barrier, dir) = (&barrier, &dir);
        for number in 0..4 {
            scope.spawn(move || {
                let mut draft = own("new", "Writer");
                draft.instructions = number.to_string();
                barrier.wait();
                create(dir.path(), &draft).unwrap();
            });
        }
    });
    let mut instructions: Vec<_> = list(dir.path())
        .roles
        .into_iter()
        .filter(|role| !role.builtin)
        .map(|role| role.brief.instructions)
        .collect();
    instructions.sort();
    assert_eq!(instructions, ["0", "1", "2", "3"]);
}
