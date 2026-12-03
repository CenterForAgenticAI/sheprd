//! Sync problems belong to their project and source, not to its name or
//! words alone: two projects sharing a name each keep their fix, and a
//! failure that returns after its source synced again shows again.
use super::*;
use crate::orchestrator::{
    Error, Request, SourceStatus, SyncState, Timing,
    view::{OrchestratorView, RepoSpec, problems::Kind, repo::Repo},
};
use std::sync::Arc;

fn dolt_down() -> SyncState {
    SyncState::Failed(Arc::new(Error::Script {
        operation: "Reading Beads",
        source: sheprd_client::Error::ScriptExit {
            status: std::process::ExitStatus::default(),
            stderr: "Error: Dolt server unreachable\nTry:\n  bd dolt start\n".into(),
        },
    }))
}

fn beads(repository: &str, state: SyncState) -> SourceStatus {
    let mut key = source(Provider::Beads);
    key.repository = repository.into();
    SourceStatus { key, state }
}

#[gpui::test]
fn projects_sharing_a_name_each_keep_their_fix(cx: &mut gpui::TestAppContext) {
    let (dir, view, cx) = empty::open(cx);
    let (groups, count) = cx.update(|_, cx| {
        view.update(cx, |view, _| {
            for team in ["team-a", "team-b"] {
                let checkout = dir.path().join(team).join("app");
                view.repos.push(Repo::start(RepoSpec {
                    key: team.into(),
                    host: "local".into(),
                    request: Request {
                        target: sheprd_client::ConnectTarget::Local,
                        checkout: checkout.to_string_lossy().into_owned(),
                        workspace_id: team.into(),
                        token: None,
                        data_root: Some(dir.path().join(format!("{team}-data"))),
                        azure_store: Default::default(),
                        gitlab_store: Default::default(),
                        timing: Timing::default(),
                    },
                }));
            }
            view.repos.remove(0);
            for repo in &mut view.repos {
                repo.snapshot.error = None;
                let checkout = repo.request.checkout.clone();
                repo.snapshot.sources = vec![beads(&checkout, dolt_down())];
            }
            let problems = view.problems();
            let groups = view
                .problem_groups(&problems)
                .into_iter()
                .map(|group| (group.kind, group.projects, group.sources.len()))
                .collect::<Vec<_>>();
            (groups, problems.len())
        })
    });
    assert_eq!(
        groups,
        [(Kind::DoltDown, vec!["app".to_owned(), "app".to_owned()], 2)]
    );
    assert_eq!(count, 2);
}

#[gpui::test]
fn a_failure_returning_after_a_sync_shows_again(cx: &mut gpui::TestAppContext) {
    let (_dir, view, cx) = empty::open(cx);
    let synced = || SyncState::Synced {
        at: Utc::now(),
        count: 1,
    };
    let set = |view: &mut OrchestratorView, state: SyncState| {
        view.repos[0].snapshot.error = None;
        view.repos[0].snapshot.sources = vec![beads("/work/app", state)];
        view.note_healthy();
    };
    let (shown_after_seen, shown_after_return) = cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            set(view, synced());
            set(view, dolt_down());
            // Seen in the list: no banner while it lasts.
            view.toggle_problems();
            view.toggle_problems();
            let after_seen = view.render_banners(cx).len();
            // It syncs again, then fails the same way.
            set(view, synced());
            set(view, dolt_down());
            (after_seen, view.render_banners(cx).len())
        })
    });
    assert_eq!((shown_after_seen, shown_after_return), (0, 1));
}
