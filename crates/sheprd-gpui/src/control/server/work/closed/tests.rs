#![allow(clippy::unwrap_used)]
use super::*;

/// A retained project as the closed projects file holds it.
fn project(id: u64, cwd: &str, key: Option<&str>, merged: bool) -> ClosedProject {
    let mut json = serde_json::json!({
        "id": format!("closed-project-{id}"),
        "scope": "local:/tmp/herdr.sock",
        "cwd": cwd,
        "label": format!("space {id}"),
        "branch": "feature",
    });
    if let Some(key) = key {
        json["worktree"] = serde_json::json!({"key": key, "label": "repo", "linked": true});
    }
    if merged {
        json["pr"] = serde_json::json!({
            "number": id,
            "url": format!("https://github.com/o/r/pull/{id}"),
            "title": "t",
            "state": "MERGED",
        });
    }
    serde_json::from_value(json).unwrap()
}

fn rows() -> Vec<Row> {
    let scope = Scope::local("/tmp/herdr.sock".as_ref());
    vec![
        Row::new(
            scope.clone(),
            project(1, "/trees/gone-merged", Some("/work/repo/.git"), true),
            Some(false),
        ),
        Row::new(
            scope.clone(),
            project(2, "/trees/kept", Some("/work/repo/.git"), false),
            Some(true),
        ),
        Row::new(
            scope.clone(),
            project(3, "/trees/other", Some("/work/other/.git"), true),
            Some(false),
        ),
        Row::new(scope, project(4, "/remote/unknown", None, false), None),
    ]
}

fn ids(rows: &[&Row]) -> Vec<String> {
    rows.iter().map(|row| row.project.id.clone()).collect()
}

fn forget(filter: ClosedFilter) -> ClosedForget {
    ClosedForget {
        filter,
        ..ClosedForget::default()
    }
}

#[test]
fn filters_narrow_together() {
    let rows = rows();
    let pick = |filter: ClosedFilter| ids(&select(&rows, &forget(filter)).unwrap());
    assert_eq!(
        pick(ClosedFilter {
            gone: true,
            ..ClosedFilter::default()
        }),
        ["closed-project-1", "closed-project-3"],
        "a folder that cannot be checked is not gone"
    );
    assert_eq!(
        pick(ClosedFilter {
            repo: Some("/work/repo".into()),
            ..ClosedFilter::default()
        }),
        ["closed-project-1", "closed-project-2"]
    );
    assert_eq!(
        pick(ClosedFilter {
            repo: Some("/work/repo/.git".into()),
            gone: true,
            merged: true,
        }),
        ["closed-project-1"]
    );
    assert_eq!(
        pick(ClosedFilter {
            repo: Some("/trees/kept".into()),
            ..ClosedFilter::default()
        }),
        ["closed-project-1", "closed-project-2"],
        "a space's folder stands for its whole repository"
    );
    assert_eq!(
        pick(ClosedFilter {
            repo: Some("/remote/unknown".into()),
            ..ClosedFilter::default()
        }),
        ["closed-project-4"],
        "a folder outside Git names only its own space"
    );
    let all = ClosedForget {
        all: true,
        ..ClosedForget::default()
    };
    assert_eq!(select(&rows, &all).unwrap().len(), 4);
}

#[test]
fn named_ids_must_all_be_known() {
    let rows = rows();
    let named = |ids: &[&str]| ClosedForget {
        ids: ids.iter().map(|id| (*id).to_owned()).collect(),
        ..ClosedForget::default()
    };
    assert_eq!(
        ids(&select(&rows, &named(&["closed-project-4", "closed-project-2"])).unwrap()),
        ["closed-project-2", "closed-project-4"]
    );
    let Err(Response::Error { code, message }) =
        select(&rows, &named(&["closed-project-2", "closed-project-9"]))
    else {
        panic!("an unknown ID is refused")
    };
    assert_eq!(code, ErrorCode::NotFound);
    assert!(message.contains("closed-project-9"), "{message}");
}

#[test]
fn requests_naming_nothing_or_too_much_are_refused() {
    let invalid = [
        Ask::Forget(ClosedForget::default()),
        Ask::Forget(ClosedForget {
            dry_run: true,
            ..ClosedForget::default()
        }),
        Ask::Forget(ClosedForget {
            ids: vec!["closed-project-1".into()],
            all: true,
            ..ClosedForget::default()
        }),
        Ask::Forget(ClosedForget {
            all: true,
            filter: ClosedFilter {
                gone: true,
                ..ClosedFilter::default()
            },
            ..ClosedForget::default()
        }),
        Ask::List(ClosedFilter {
            repo: Some("relative/repo".into()),
            ..ClosedFilter::default()
        }),
    ];
    for ask in &invalid {
        assert!(validate(ask).is_err());
    }
    assert!(validate(&Ask::List(ClosedFilter::default())).is_ok());
    assert!(
        validate(&Ask::Forget(ClosedForget {
            all: true,
            dry_run: true,
            ..ClosedForget::default()
        }))
        .is_ok()
    );
}

#[test]
fn listed_spaces_carry_their_folder_state_and_pull_request() {
    let rows = rows();
    let listed = info(&rows[0]);
    assert_eq!(listed.exists, Some(false));
    assert!(listed.linked);
    assert_eq!(listed.repository.as_deref(), Some("/work/repo/.git"));
    let pr = listed.pr.unwrap();
    assert_eq!((pr.number, pr.state.as_str()), (1, "MERGED"));
    let plain = info(&rows[3]);
    assert_eq!((plain.exists, plain.linked, plain.pr), (None, false, None));
}

#[test]
fn long_answers_keep_the_spaces_that_fit_and_count_the_rest() {
    let rows = rows();
    let size = |row: &Row| serde_json::to_vec(&info(row)).unwrap().len() + 1;
    let budget = size(&rows[0]) + size(&rows[1]);
    let (kept, omitted) = fitting(rows.iter().map(info), budget);
    let kept: Vec<_> = kept.into_iter().map(|space| space.id).collect();
    assert_eq!(kept, ["closed-project-1", "closed-project-2"]);
    assert_eq!(omitted, 2);
    let (all, none) = fitting(rows.iter().map(info), REPLY_BUDGET);
    assert_eq!((all.len(), none), (4, 0));
    // The largest a kept space can be still leaves room for many.
    let mut huge = project(5, &format!("/{}", "a".repeat(4000)), None, true);
    huge.worktree = project(6, "/x", Some(&format!("/{}", "k".repeat(8000))), false).worktree;
    let huge = Row::new(rows[0].scope.clone(), huge, Some(true));
    assert!(size(&huge) * 20 < REPLY_BUDGET);
}

#[test]
fn closed_space_requests_wait_for_the_folder_check() {
    let op = crate::control::protocol::work::WorkOp::ClosedList {
        filter: ClosedFilter::default(),
    };
    assert_eq!(op.wait_seconds(), CHECK_WAIT_SECONDS);
}

#[test]
fn folder_state_is_read_from_disk() {
    let dir = std::env::temp_dir();
    assert_eq!(folder_exists(dir.to_str().unwrap()), Some(true));
    let missing = dir.join(format!("sheprd-missing-{}", uuid::Uuid::new_v4()));
    assert_eq!(folder_exists(missing.to_str().unwrap()), Some(false));
}

mod served {
    use super::super::super::super::{Watches, socket};
    use super::*;
    use crate::{
        SheprdWindow,
        control::protocol::{Call, Request, work::WorkOp},
        sidebar::layout_tests::fixture_window,
    };
    use gpui::{Entity, VisualTestContext};

    fn workspace(cwd: &str) -> sheprd_session::Workspace {
        sheprd_session::Workspace {
            ahead_behind: None,
            branch: Some("feature".into()),
            cwd: cwd.into(),
            custom_label: false,
            id: "w_1".into(),
            keeper: sheprd_session::Keeper::Herdr1,
            label: "feature".into(),
            status: sheprd_client::protocol::AgentStatus::Unknown,
            tabs: Vec::new(),
            tokens: Vec::new(),
            worktree: Some(sheprd_session::Worktree {
                key: "/work/repo/.git".into(),
                label: "repo".into(),
                linked: true,
            }),
        }
    }

    fn window(cx: &mut gpui::TestAppContext) -> (Entity<SheprdWindow>, &mut VisualTestContext) {
        cx.add_window_view(fixture_window)
    }

    /// Sends `op` over a real control socket and serves it, ticking the
    /// parked request until the folder check answers.
    fn ask(op: WorkOp, cx: &mut VisualTestContext) -> Response {
        let address = socket::test_address();
        let server = socket::Server::bind(&address.path).unwrap();
        let path = server.path().to_owned();
        let request = Request::Work(Call {
            caller: Caller::default(),
            op: op.clone(),
        });
        let waiting = std::thread::spawn(move || socket::call(&path, &request));
        let incoming = server.next().unwrap();
        let mut watches = Watches::default();
        let call = Call {
            caller: Caller::default(),
            op,
        };
        cx.cx
            .update(|cx| super::super::super::serve(call, incoming, &mut watches, cx));
        let started = std::time::Instant::now();
        while !waiting.is_finished() {
            assert!(started.elapsed() < Duration::from_secs(10));
            cx.cx.update(|cx| watches.serve(cx));
            std::thread::sleep(Duration::from_millis(5));
        }
        waiting.join().unwrap().unwrap()
    }

    fn spaces(response: Response) -> (Vec<ClosedSpaceInfo>, bool, bool) {
        let Response::Work {
            reply:
                Reply::ClosedSpaces {
                    spaces,
                    forgotten,
                    dry_run,
                    ..
                },
        } = response
        else {
            panic!("not closed spaces: {response:?}")
        };
        (spaces, forgotten, dry_run)
    }

    #[gpui::test]
    fn gone_closed_spaces_are_listed_then_forgotten_and_folders_stay(
        cx: &mut gpui::TestAppContext,
    ) {
        let (view, cx) = window(cx);
        let dir = tempfile::tempdir().unwrap();
        let kept = dir.path().join("kept");
        std::fs::create_dir(&kept).unwrap();
        let gone = dir.path().join("gone");
        let (kept, gone) = (
            kept.to_str().unwrap().to_owned(),
            gone.to_str().unwrap().to_owned(),
        );
        let scope = view.read_with(cx, |view, _| crate::browser::scope(&view.endpoints[0]));
        assert!(scope.is_local());
        cx.cx.update(|cx| {
            Store::update(cx, |store| {
                store.remember_closed_project(&scope, "boot", &workspace(&kept), None);
                store.remember_closed_project(&scope, "boot", &workspace(&gone), None);
            });
        });

        let (listed, forgotten, _) = spaces(ask(
            WorkOp::ClosedList {
                filter: ClosedFilter::default(),
            },
            cx,
        ));
        assert!(!forgotten);
        let states: Vec<_> = listed
            .iter()
            .map(|space| (space.path.as_str(), space.exists))
            .collect();
        assert_eq!(
            states,
            [(kept.as_str(), Some(true)), (gone.as_str(), Some(false))]
        );

        let gone_only = ClosedFilter {
            gone: true,
            ..ClosedFilter::default()
        };
        let (would, forgotten, dry_run) = spaces(ask(
            WorkOp::ClosedForget(ClosedForget {
                filter: gone_only.clone(),
                dry_run: true,
                ..ClosedForget::default()
            }),
            cx,
        ));
        assert_eq!((would.len(), forgotten, dry_run), (1, false, true));
        cx.cx.update(|cx| {
            assert_eq!(cx.global::<Store>().closed_projects(&scope).count(), 2);
        });

        let (went, forgotten, _) = spaces(ask(WorkOp::ClosedForget(forget(gone_only.clone())), cx));
        assert!(forgotten);
        assert_eq!(went[0].path, gone);
        cx.cx.update(|cx| {
            let left: Vec<_> = cx
                .global::<Store>()
                .closed_projects(&scope)
                .map(|project| project.cwd.clone())
                .collect();
            assert_eq!(left, std::slice::from_ref(&kept));
        });
        assert!(Path::new(&kept).is_dir(), "the folder stays");
        // Nothing left to match: an empty answer, which the CLI exits 4 on.
        let (none, _, _) = spaces(ask(WorkOp::ClosedForget(forget(gone_only)), cx));
        assert!(none.is_empty());

        let unknown = ask(
            WorkOp::ClosedForget(ClosedForget {
                ids: vec!["closed-project-404".into()],
                ..ClosedForget::default()
            }),
            cx,
        );
        assert!(matches!(
            unknown,
            Response::Error {
                code: ErrorCode::NotFound,
                ..
            }
        ));
    }
}
