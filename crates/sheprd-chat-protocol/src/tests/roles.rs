use super::*;

fn role(id: &str) -> Role {
    Role {
        id: id.to_owned(),
        name: id.to_uppercase(),
        icon: RoleIcon::Shield,
        color: RoleColor::Teal,
    }
}

#[test]
fn each_entry_keeps_the_role_it_was_written_under() {
    let mut roles = Roles::default();
    assert_eq!(roles.current(), None);
    roles.switch(Some(role("builder")), None);
    roles.switch(Some(role("auditor")), Some(EntryId(4)));
    roles.switch(None, Some(EntryId(9)));
    assert_eq!(roles.at(EntryId(0)), Some(&role("builder")));
    assert_eq!(roles.at(EntryId(4)), Some(&role("builder")));
    assert_eq!(roles.at(EntryId(5)), Some(&role("auditor")));
    assert_eq!(roles.at(EntryId(10)), None);
    assert_eq!(roles.current(), None);
    assert!(roles.is_valid());
}

#[test]
fn a_role_dropped_before_anything_was_said_leaves_no_trace() {
    let mut roles = Roles::default();
    roles.switch(Some(role("builder")), None);
    let before = roles.clone();
    roles.switch(Some(role("auditor")), Some(EntryId(3)));
    roles.switch(Some(role("builder")), Some(EntryId(3)));
    assert_eq!(roles, before);
    roles.switch(None, None);
    assert_eq!(roles, Roles::default());
}

#[test]
fn stretches_stay_bounded() {
    let mut roles = Roles::default();
    for id in 0..200 {
        let name = if id % 2 == 0 { "builder" } else { "auditor" };
        roles.switch(Some(role(name)), Some(EntryId(id)));
    }
    assert_eq!(roles.stretches.len(), role::MAX_ROLE_STRETCHES);
    assert!(roles.is_valid());
}

#[test]
fn names_that_could_leave_their_quotes_are_refused() {
    assert!(role("security-auditor").is_valid());
    for id in ["", "-a", "../x", "A", "a b", "a.md"] {
        assert!(!is_role_id(id), "{id:?}");
    }
    for name in ["", "  ", "a\"b", "<b>", "a\nb", "a\u{202e}b"] {
        assert!(!is_role_name(name), "{name:?}");
    }
    let mut transcript = Transcript::new("Claude");
    let mut roles = Roles::default();
    roles.switch(
        Some(Role {
            name: "\"".into(),
            ..role("x")
        }),
        None,
    );
    assert!(transcript.apply(&Change::Roles { roles }).is_err());
    assert_eq!(transcript.roles, None);
}

#[test]
fn an_unknown_icon_or_color_still_reads() {
    let read: Role = serde_json::from_value(serde_json::json!({
        "id": "chef", "name": "Chef", "icon": "whisk", "color": "plaid",
    }))
    .unwrap();
    assert_eq!((read.icon, read.color), (RoleIcon::Other, RoleColor::Other));
    let wire = serde_json::to_value(role("a")).unwrap();
    assert_eq!(wire["icon"], "shield");
    assert_eq!(wire["color"], "teal");
}

#[test]
fn a_brief_is_flat_and_bounded() {
    let brief = RoleBrief {
        role: role("auditor"),
        instructions: "Audit.".into(),
        model: Some("fable".into()),
        modes: vec!["plan".into()],
    };
    assert!(brief.is_valid());
    let command = Command::SetRole {
        role: Some(Box::new(brief.clone())),
    };
    let wire = serde_json::to_value(&command).unwrap();
    assert_eq!(wire["command"], "set_role");
    assert_eq!(wire["role"]["id"], "auditor");
    assert_eq!(serde_json::from_value::<Command>(wire).unwrap(), command);
    let long = RoleBrief {
        instructions: "x".repeat(MAX_ROLE_INSTRUCTIONS + 1),
        ..brief
    };
    assert!(!long.is_valid());
}
