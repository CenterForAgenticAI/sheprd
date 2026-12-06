use super::*;

fn round_trip(op: WorkOp) -> String {
    let request = Request::Work(Call {
        caller: Caller::default(),
        op,
    });
    let text = serde_json::to_string(&request).unwrap();
    assert_eq!(serde_json::from_str::<Request>(&text).unwrap(), request);
    text
}

#[test]
fn closed_space_requests_have_a_stable_wire_form() {
    assert!(
        round_trip(WorkOp::ClosedList {
            filter: ClosedFilter::default(),
        })
        .ends_with(r#""op":{"op":"closed_list"}}"#)
    );
    let text = round_trip(WorkOp::ClosedForget(ClosedForget {
        filter: ClosedFilter {
            repo: Some("/work/repo".into()),
            gone: true,
            merged: false,
        },
        dry_run: true,
        ..ClosedForget::default()
    }));
    assert!(text.ends_with(
        r#""op":{"op":"closed_forget","filter":{"repo":"/work/repo","gone":true},"dry_run":true}}"#
    ));
    round_trip(WorkOp::ClosedForget(ClosedForget {
        ids: vec!["closed-project-1".into(), "closed-project-2".into()],
        ..ClosedForget::default()
    }));
    round_trip(WorkOp::ClosedForget(ClosedForget {
        all: true,
        ..ClosedForget::default()
    }));
}

#[test]
fn closed_space_requests_reject_unknown_fields() {
    for invalid in [
        r#"{"method":"work","caller":{},"op":{"op":"closed_forget","delete":true}}"#,
        r#"{"method":"work","caller":{},"op":{"op":"closed_forget","filter":{"folder":true}}}"#,
        r#"{"method":"work","caller":{},"op":{"op":"closed_list","ids":["x"]}}"#,
    ] {
        assert!(
            serde_json::from_str::<Request>(invalid).is_err(),
            "{invalid}"
        );
    }
}

#[test]
fn closed_space_replies_round_trip() {
    let response = Response::Work {
        reply: Reply::ClosedSpaces {
            spaces: vec![ClosedSpaceInfo {
                id: "closed-project-1".into(),
                host: "Local".into(),
                label: "PR 328 notes".into(),
                path: "/work/trees/notes".into(),
                exists: Some(false),
                branch: Some("notes".into()),
                repository: Some("/work/repo/.git".into()),
                linked: true,
                pr: Some(ClosedSpacePr {
                    number: 328,
                    state: "MERGED".into(),
                    url: "https://github.com/o/r/pull/328".into(),
                }),
            }],
            forgotten: true,
            dry_run: false,
            omitted: 0,
        },
    };
    let text = serde_json::to_string(&response).unwrap();
    assert_eq!(serde_json::from_str::<Response>(&text).unwrap(), response);
    assert!(!text.contains("dry_run"), "{text}");
    assert!(!text.contains("omitted"), "{text}");
}
