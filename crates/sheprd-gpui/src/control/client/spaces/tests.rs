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

#[test]
fn created_space_prints_tab_separated_columns() {
    let kept = SpaceInfo {
        host: "local".into(),
        workspace: "core-1".into(),
        backend: sheprd_backend::TerminalBackend::Core,
        label: "api".into(),
        path: Some("/work/api".into()),
        pane: None,
    };
    assert_eq!(
        created_line(&kept),
        "local\tcore-1\therdr-core\tapi\t/work/api"
    );

    let herdr = SpaceInfo {
        host: "local".into(),
        workspace: "w9".into(),
        backend: sheprd_backend::TerminalBackend::Herdr,
        label: "api".into(),
        path: None,
        pane: Some("w9:p1".into()),
    };
    assert_eq!(created_line(&herdr), "local\tw9\therdr\tapi\t-\tw9:p1");

    let hostile = SpaceInfo {
        host: "local\u{1b}[31m".into(),
        workspace: "w9\r\n".into(),
        backend: sheprd_backend::TerminalBackend::Herdr,
        label: "\u{1b}]52;c;Zm9v\u{7}api".into(),
        path: Some("/work/\tapi".into()),
        pane: Some("w9:p1\u{1b}[2J".into()),
    };
    let line = created_line(&hostile);
    assert!(
        !line.chars().any(|c| c != '\t' && c.is_control()),
        "control characters must be stripped: {line:?}"
    );
}

#[test]
fn space_close_prints_one_line_per_id_with_busy_terminals() {
    use crate::control::protocol::work::SpaceCloseOutcome;
    let spaces = [
        SpaceCloseInfo {
            workspace: "space-1".into(),
            label: Some("fix".into()),
            outcome: SpaceCloseOutcome::Closed,
            busy: Vec::new(),
            path: None,
            panes: Vec::new(),
        },
        SpaceCloseInfo {
            workspace: "space-2".into(),
            label: Some("agent\u{1b}[2J".into()),
            outcome: SpaceCloseOutcome::Busy,
            busy: vec!["t1".into(), "t2".into()],
            path: None,
            panes: Vec::new(),
        },
        SpaceCloseInfo {
            workspace: "space-3".into(),
            label: None,
            outcome: SpaceCloseOutcome::NotFound,
            busy: Vec::new(),
            path: None,
            panes: Vec::new(),
        },
    ];
    assert_eq!(
        close_lines(&spaces),
        "space-1\tclosed\tfix\n\
         space-2\tbusy\tagent[2J\tagents working or waiting in t1,t2; --force closes it\n\
         space-3\tnot found\t-"
    );
}

#[test]
fn space_list_prints_every_kept_space_and_marks_the_callers() {
    let spaces = [
        KeptSpaceInfo {
            workspace: "space-1".into(),
            label: "notes\u{1b}[2J".into(),
            path: "/tmp/notes".into(),
            own: false,
        },
        KeptSpaceInfo {
            workspace: "space-2".into(),
            label: "fix".into(),
            path: "/src/app".into(),
            own: true,
        },
    ];
    assert_eq!(
        list_lines(&spaces, 0),
        "space-1\tnotes[2J\t/tmp/notes\nspace-2\tfix\t/src/app\town"
    );
    assert_eq!(
        list_lines(&spaces[..1], 2),
        "space-1\tnotes[2J\t/tmp/notes\n... and 2 more not shown"
    );
}
