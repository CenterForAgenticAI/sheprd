use super::*;

#[test]
fn space_close_has_a_stable_wire_form() {
    let op = WorkOp::SpaceClose {
        ids: vec!["space-1".into()],
        force: false,
        dry_run: true,
    };
    let text = serde_json::to_string(&op).unwrap();
    assert_eq!(
        text,
        r#"{"op":"space_close","ids":["space-1"],"dry_run":true}"#
    );
    assert_eq!(serde_json::from_str::<WorkOp>(&text).unwrap(), op);

    let reply = Reply::SpacesClosed {
        spaces: vec![
            SpaceCloseInfo {
                workspace: "space-1".into(),
                label: Some("fix".into()),
                outcome: SpaceCloseOutcome::Busy,
                busy: vec!["t1".into()],
                path: None,
                panes: Vec::new(),
            },
            SpaceCloseInfo {
                workspace: "space-2".into(),
                label: None,
                outcome: SpaceCloseOutcome::NotFound,
                busy: Vec::new(),
                path: None,
                panes: Vec::new(),
            },
        ],
        dry_run: false,
    };
    let text = serde_json::to_string(&reply).unwrap();
    assert_eq!(
        text,
        r#"{"kind":"spaces_closed","spaces":[{"workspace":"space-1","label":"fix","outcome":"busy","busy":["t1"]},{"workspace":"space-2","outcome":"not_found"}]}"#
    );
    assert_eq!(serde_json::from_str::<Reply>(&text).unwrap(), reply);
}

#[test]
fn only_closed_and_would_close_close() {
    assert!(SpaceCloseOutcome::Closed.closes());
    assert!(SpaceCloseOutcome::WouldClose.closes());
    for outcome in [
        SpaceCloseOutcome::NotFound,
        SpaceCloseOutcome::Caller,
        SpaceCloseOutcome::Busy,
    ] {
        assert!(!outcome.closes());
    }
}

#[test]
fn space_list_has_a_stable_wire_form() {
    let op = WorkOp::SpaceList {};
    let text = serde_json::to_string(&op).unwrap();
    assert_eq!(text, r#"{"op":"space_list"}"#);
    assert_eq!(serde_json::from_str::<WorkOp>(&text).unwrap(), op);

    let reply = Reply::KeptSpaces {
        spaces: vec![
            KeptSpaceInfo {
                workspace: "space-1".into(),
                label: "notes".into(),
                path: "/tmp/notes".into(),
                own: true,
            },
            KeptSpaceInfo {
                workspace: "space-2".into(),
                label: "fix".into(),
                path: "/src/app".into(),
                own: false,
            },
        ],
        omitted: 0,
    };
    let text = serde_json::to_string(&reply).unwrap();
    assert_eq!(
        text,
        r#"{"kind":"kept_spaces","spaces":[{"workspace":"space-1","label":"notes","path":"/tmp/notes","own":true},{"workspace":"space-2","label":"fix","path":"/src/app"}]}"#
    );
    assert_eq!(serde_json::from_str::<Reply>(&text).unwrap(), reply);
    let reply = Reply::KeptSpaces {
        spaces: Vec::new(),
        omitted: 3,
    };
    let text = serde_json::to_string(&reply).unwrap();
    assert_eq!(text, r#"{"kind":"kept_spaces","spaces":[],"omitted":3}"#);
    assert_eq!(serde_json::from_str::<Reply>(&text).unwrap(), reply);
}
