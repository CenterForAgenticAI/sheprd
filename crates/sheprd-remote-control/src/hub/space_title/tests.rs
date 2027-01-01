use super::*;

fn called(label: &str, named: NamedBy) -> Workspace {
    Workspace {
        id: "space-a".into(),
        label: label.into(),
        named,
        cwd: "/code/app/worktree-green-meadow-54ab".into(),
    }
}

fn given(title: &str, over: Option<&str>) -> SpaceTitle {
    SpaceTitle {
        title: title.into(),
        over: over.map(str::to_owned),
    }
}

#[test]
fn a_title_replaces_only_a_name_that_stands_in_or_the_agents_it_was_asked_to() {
    let first = given("Fix login", None);
    let next = given("Ship it", Some("Fix login"));
    for (workspace, title, takes) in [
        (called("app", NamedBy::Nobody), &first, true),
        (
            called("Please fix the login", NamedBy::Prompt),
            &first,
            true,
        ),
        // The worktree's own made-up name, though a desktop wrote it as given.
        (
            called("worktree/green-meadow-54ab", NamedBy::Person),
            &first,
            true,
        ),
        (called("Fix login", NamedBy::Agent), &next, true),
        // The person's, whatever the agent was asked or it looks like.
        (called("Mine", NamedBy::Person), &first, false),
        (called("Fix login", NamedBy::Person), &next, false),
        (called("release-notes-2026", NamedBy::Person), &first, false),
        // An agent's, but not the one it was asked to replace.
        (called("Other", NamedBy::Agent), &next, false),
        (called("Fix login", NamedBy::Agent), &first, false),
    ] {
        let edit = rename(&workspace, title);
        assert_eq!(edit.is_some(), takes, "{workspace:?} {title:?}");
    }
}

#[cfg(unix)]
mod daemon;
