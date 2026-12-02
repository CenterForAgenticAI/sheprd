//! Sync problems: one per project and kind, grouped by what fixes them in
//! the header chip's list, and a banner only for what needs the person now.
use super::*;
use crate::orchestrator::{
    Error, Request, SourceStatus, SyncState, Timing,
    view::{Menu, OrchestratorView, RepoSpec, problems::Kind, repo::Repo},
};
use std::sync::Arc;

/// Adds checkouts `names` beside the view's own, each its own project.
fn add_projects(view: &mut OrchestratorView, dir: &std::path::Path, names: &[&str]) {
    for name in names {
        view.repos.push(Repo::start(RepoSpec {
            key: (*name).into(),
            host: "local".into(),
            request: Request {
                target: sheprd_client::ConnectTarget::Local,
                checkout: dir.join(name).to_string_lossy().into_owned(),
                workspace_id: (*name).into(),
                token: None,
                data_root: Some(dir.join(format!("{name}-data"))),
                azure_store: Default::default(),
                gitlab_store: Default::default(),
                timing: Timing::default(),
            },
        }));
    }
}

fn failed(provider: Provider, repository: &str, error: Error) -> SourceStatus {
    let mut key = source(provider);
    key.repository = repository.into();
    SourceStatus {
        key,
        state: SyncState::Failed(Arc::new(error)),
    }
}

fn hidden() -> Error {
    Error::Github(Box::new(sheprd_github::Error::RepositoryHidden {
        repository: "penso/app".into(),
        app_token: true,
    }))
}

fn dolt_down() -> Error {
    Error::Script {
        operation: "Reading Beads",
        source: sheprd_client::Error::ScriptExit {
            status: std::process::ExitStatus::default(),
            stderr: "Error: Dolt server unreachable\nTry:\n  bd dolt start\n".into(),
        },
    }
}

#[gpui::test]
fn one_failure_shared_by_checkouts_is_one_problem_per_project(cx: &mut gpui::TestAppContext) {
    let (dir, view, cx) = empty::open(cx);
    let (problems, groups, banners) = cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            add_projects(view, dir.path(), &["second", "third"]);
            for repo in &mut view.repos {
                repo.snapshot.error = None;
                repo.snapshot.sources = vec![failed(Provider::Github, "penso/app", Error::Busy)];
            }
            // The same failure from another source of one project is one.
            view.repos[2].snapshot.sources.push(failed(
                Provider::Github,
                "penso/other",
                Error::Busy,
            ));
            let problems = view.problems();
            let groups = view.problem_groups(&problems);
            (problems.len(), groups.len(), view.render_banners(cx).len())
        })
    });
    // One group naming all three, and nothing urgent enough for a banner.
    assert_eq!((problems, groups, banners), (3, 1, 0));
}

#[gpui::test]
fn problems_group_by_what_fixes_them(cx: &mut gpui::TestAppContext) {
    let (dir, view, cx) = empty::open(cx);
    let groups = cx.update(|_, cx| {
        view.update(cx, |view, _| {
            add_projects(view, dir.path(), &["second", "third", "fourth"]);
            let unreached = Error::Script {
                operation: "Reading the repository",
                source: sheprd_client::Error::ScriptTimeout,
            };
            view.repos[0].snapshot.sources = vec![failed(Provider::Github, "a/a", hidden())];
            view.repos[1].snapshot.sources = vec![failed(Provider::Github, "b/b", hidden())];
            view.repos[2].snapshot.sources = vec![failed(Provider::Beads, "/c", dolt_down())];
            view.repos[3].snapshot.error = Some(Arc::new(unreached));
            for repo in &mut view.repos[..3] {
                repo.snapshot.error = None;
            }
            let problems = view.problems();
            view.problem_groups(&problems)
                .into_iter()
                .map(|group| (group.kind, group.projects.len(), group.sources.len()))
                .collect::<Vec<_>>()
        })
    });
    assert_eq!(
        groups,
        [
            (Kind::AppNotInstalled, 2, 0),
            (Kind::DoltDown, 1, 1),
            (Kind::Unreachable, 1, 0),
        ]
    );
}

#[gpui::test]
fn the_chip_lists_the_problems_and_marks_them_seen(cx: &mut gpui::TestAppContext) {
    let (_dir, view, cx) = empty::open(cx);
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.repos[0].snapshot.error = None;
            view.repos[0].snapshot.sources = vec![failed(Provider::Github, "a/a", hidden())];
            cx.notify();
        })
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("orchestrator-banner").is_none());
    let chip = cx.debug_bounds("orchestrator-problems").unwrap();
    cx.simulate_click(chip.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("orchestrator-problems-list").is_some());
    assert!(cx.debug_bounds("orchestrator-problem-fix-0").is_some());
    let (menu, seen) = cx.update(|_, cx| {
        let view = view.read(cx);
        (view.menu, view.problem_state.seen.len())
    });
    assert_eq!((menu, seen), (Some(Menu::Problems), 1));
}

#[gpui::test]
fn a_project_that_stops_syncing_shows_a_banner_until_dismissed(cx: &mut gpui::TestAppContext) {
    let (_dir, view, cx) = empty::open(cx);
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.repos[0].snapshot.error = None;
            view.repos[0].snapshot.sources = vec![SourceStatus {
                key: source(Provider::Github),
                state: SyncState::Synced {
                    at: Utc::now(),
                    count: 1,
                },
            }];
            view.note_healthy();
            view.repos[0].snapshot.sources =
                vec![failed(Provider::Github, "penso/app", Error::Busy)];
            cx.notify();
        })
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("orchestrator-banner").is_some());
    let dismiss = cx.debug_bounds("orchestrator-banner-dismiss").unwrap();
    cx.simulate_click(dismiss.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("orchestrator-banner").is_none());
    // Still listed under the chip.
    assert!(cx.debug_bounds("orchestrator-problems").is_some());
}

#[gpui::test]
fn a_failed_script_reads_as_what_it_said(cx: &mut gpui::TestAppContext) {
    let (_dir, view, cx) = empty::open(cx);
    let kind = cx.update(|_, cx| {
        view.update(cx, |view, _| {
            let denied = Error::Script {
                operation: "Reading Beads",
                source: sheprd_client::Error::ScriptExit {
                    status: std::process::ExitStatus::default(),
                    stderr: "Error: open /work/.beads/issues.jsonl: permission denied\n".into(),
                },
            };
            view.repos[0].snapshot.error = None;
            view.repos[0].snapshot.sources = vec![failed(Provider::Beads, "/work", denied)];
            view.problems().remove(0).kind
        })
    });
    let Kind::Other(text) = kind else {
        panic!("not another kind: {kind:?}");
    };
    let text = text.replace(['\u{2068}', '\u{2069}'], "");
    assert_eq!(
        text,
        "Beads: Reading Beads failed: open /work/.beads/issues.jsonl: permission denied"
    );
}

#[gpui::test]
fn a_cached_repository_unreachable_on_open_stays_in_the_chip(cx: &mut gpui::TestAppContext) {
    let (_dir, view, cx) = empty::open(cx);
    let unreached = || Error::Script {
        operation: "Reading the repository",
        source: sheprd_client::Error::ScriptTimeout,
    };
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            let target = view.repos[0].request.target.clone();
            let info = crate::orchestrator::repo::parse(
                &target,
                "common\t/work/app/.git\nmain\t/work/app\nbeads\t0\n",
            )
            .unwrap();
            // Shown from the cache while detection waits on the host.
            view.repos[0].snapshot.repo = Some(info);
            view.repos[0].snapshot.repo_reached = false;
            view.repos[0].snapshot.error = None;
            view.note_healthy();
            // The opening check cannot reach the host: chip only, no banner.
            view.repos[0].snapshot.error = Some(Arc::new(unreached()));
            view.note_healthy();
            cx.notify();
        })
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("orchestrator-banner").is_none());
    assert!(cx.debug_bounds("orchestrator-problems").is_some());

    // Once the host answers live, a later failure does show a banner.
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.repos[0].snapshot.repo_reached = true;
            view.repos[0].snapshot.error = None;
            view.note_healthy();
            view.repos[0].snapshot.repo_reached = false;
            view.repos[0].snapshot.error = Some(Arc::new(unreached()));
            view.note_healthy();
            cx.notify();
        })
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("orchestrator-banner").is_some());
}
