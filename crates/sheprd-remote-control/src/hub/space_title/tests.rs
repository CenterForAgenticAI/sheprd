use super::*;

fn called(label: &str, custom: bool, titled: bool) -> Workspace {
    Workspace {
        id: "space-a".into(),
        label: label.into(),
        custom,
        cwd: "/code/app".into(),
        titled,
    }
}

fn given(title: &str, over: Option<&str>) -> SpaceTitle {
    SpaceTitle {
        title: title.into(),
        over: over.map(str::to_owned),
    }
}

#[test]
fn a_title_replaces_only_a_name_nobody_gave_or_the_agents_it_was_asked_to() {
    let first = given("Fix login", None);
    let next = given("Ship it", Some("Fix login"));
    for (workspace, title, takes) in [
        (called("green-meadow-54ab", false, false), &first, true),
        (called("green-meadow-54ab", true, false), &first, true),
        (called("Fix login", true, true), &next, true),
        // The person's, whatever the agent was asked.
        (called("Mine", true, false), &first, false),
        (called("Fix login", true, false), &next, false),
        // An agent's, but not the one it was asked to replace.
        (called("Other", true, true), &next, false),
        (called("Fix login", true, true), &first, false),
    ] {
        let edit = rename(Some(&workspace), title);
        assert_eq!(edit.is_some(), takes, "{workspace:?} {title:?}");
    }
    assert_eq!(rename(None, &first), None, "one kept elsewhere");
}
