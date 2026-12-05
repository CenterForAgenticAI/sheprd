use super::*;
use crate::control::protocol::work::ClosedSpacePr;

fn info(id: &str, exists: Option<bool>, merged: bool) -> ClosedSpaceInfo {
    ClosedSpaceInfo {
        id: id.into(),
        host: "Local".into(),
        label: "PR 328 notes".into(),
        path: "/work/trees/notes".into(),
        exists,
        branch: Some("notes".into()),
        repository: Some("/work/repo/.git".into()),
        linked: true,
        pr: merged.then(|| ClosedSpacePr {
            number: 328,
            state: "MERGED".into(),
            url: "https://github.com/o/r/pull/328".into(),
        }),
    }
}

#[test]
fn closed_spaces_print_one_tab_separated_line_each() {
    let spaces = [
        info("closed-project-1", Some(false), true),
        info("closed-project-2", None, false),
    ];
    assert_eq!(
        describe(&spaces, false, false, 0),
        "closed-project-1\tgone\t#328 merged\tnotes\tPR 328 notes\t/work/trees/notes\n\
         closed-project-2\tunknown\t-\tnotes\tPR 328 notes\t/work/trees/notes"
    );
}

#[test]
fn forgets_say_what_they_did_or_would_do() {
    let spaces = [info("closed-project-1", Some(true), false)];
    assert!(describe(&spaces, false, true, 0).starts_with("Would forget 1 closed space:\n"));
    assert!(describe(&spaces, true, false, 0).starts_with("Forgot 1 closed space; their folders"));
    assert_eq!(describe(&[], true, false, 0), "No closed spaces matched");
    let cut = describe(&spaces, true, false, 2);
    assert!(cut.starts_with("Forgot 3 closed spaces;"), "{cut}");
    assert!(
        cut.ends_with("... and 2 more not shown; narrow with --repo"),
        "{cut}"
    );
}
