//! IDs, folders, and branches repeat between hosts, so what a space was
//! created from is only looked for on the space's own host.

use super::*;
use crate::orchestrator::{OrchestratorView, Repository, repo::RepoInfo, view::WorkspaceQuery};
use sheprd_client::ConnectTarget;
use std::sync::Arc;

const FOLDER: &str = "/repo/wt";
const BRANCH: &str = "agent/42-fix";
const GIT_DIR: &str = "/repo/.git";

fn ssh() -> ConnectTarget {
    ConnectTarget::Ssh {
        target: "build-host".into(),
        session: "default".into(),
    }
}

/// A run of `key` in workspace `w4`, on [`BRANCH`] in [`FOLDER`].
fn run(key: &str) -> Run {
    Run {
        id: "run-1".into(),
        item_key: key.into(),
        workspace: Some(Workspace {
            backend: Backend::Herdr,
            id: "w4".into(),
            host: None,
            path: Some(FOLDER.into()),
            branch: BRANCH.into(),
        }),
        agent: "claude".into(),
        model: None,
        state: RunState::Running,
        message: None,
        session_id: None,
        started_at: at("2026-10-05T01:00:00Z"),
        updated_at: at("2026-10-05T01:00:00Z"),
        owner: Owner::Sheprd,
    }
}

fn session(target: ConnectTarget, pane: Pane) -> HerdrSession {
    HerdrSession {
        checkout_token: None,
        adopted: None,
        run_id: "run-1".into(),
        host: None,
        target: Some(target),
        session: None,
        pane,
        agent_name: "claude".into(),
        updated_at: at("2026-10-05T01:00:00Z"),
    }
}

/// What a lookup on `target` finds by workspace ID, by folder, and by branch.
fn found(view: &OrchestratorView, target: &ConnectTarget) -> [Option<String>; 3] {
    [
        ("w4", "", None, None),
        ("other", FOLDER, None, None),
        ("other", "", Some(BRANCH), Some(GIT_DIR)),
    ]
    .map(|(workspace_id, cwd, branch, repo_key)| {
        view.item_for_workspace(&WorkspaceQuery {
            target,
            host: None,
            session: None,
            workspace_id,
            cwd,
            branch,
            repo_key,
            terminals: &[],
        })
        .map(|item| item.identifier.clone())
    })
}

#[gpui::test]
fn a_run_is_matched_only_on_its_sessions_host(cx: &mut gpui::TestAppContext) {
    let (_dir, view, cx) = empty::open(cx);
    cx.update(|_, cx| {
        view.update(cx, |view, _| {
            let issue = item(Provider::Github, "42", "Fix", "2026-10-05T00:00:00Z");
            let runs = Arc::new(vec![run(&issue.key.canonical())]);
            let repo = view.repo_mut();
            repo.snapshot.repo = Some(RepoInfo {
                repository: Repository::Local(GIT_DIR.into()),
                main_root: "/repo".into(),
                beads: false,
                beads_root: None,
                remote: None,
            });
            repo.snapshot.items = Arc::new(vec![issue]);
            repo.snapshot.runs = runs;

            let every = [(); 3].map(|()| Some("42".to_owned()));
            for pane in [
                Pane::Pending,
                Pane::Herdr1 {
                    workspace_id: "w4".into(),
                    pane_id: "p4".into(),
                },
            ] {
                view.repo_mut().snapshot.sessions =
                    Arc::new(vec![session(ConnectTarget::Local, pane.clone())]);
                assert_eq!(found(view, &ConnectTarget::Local), every);
                assert_eq!(found(view, &ssh()), [None, None, None]);

                view.repo_mut().snapshot.sessions = Arc::new(vec![session(ssh(), pane)]);
                assert_eq!(found(view, &ConnectTarget::Local), [None, None, None]);
            }
        });
    });
}

#[gpui::test]
fn an_item_branch_is_matched_only_on_its_repositorys_host(cx: &mut gpui::TestAppContext) {
    let (_dir, view, cx) = empty::open(cx);
    cx.update(|_, cx| {
        view.update(cx, |view, _| {
            let issue = item(Provider::Github, "42", "Fix", "2026-10-05T00:00:00Z");
            let branch = crate::orchestrator::naming::branch(&issue);
            view.repo_mut().snapshot.items = Arc::new(vec![issue]);
            let named = |target: &ConnectTarget| {
                view.item_for_workspace(&WorkspaceQuery {
                    target,
                    host: None,
                    session: None,
                    workspace_id: "w4",
                    cwd: FOLDER,
                    branch: Some(&branch),
                    repo_key: None,
                    terminals: &[],
                })
                .map(|item| item.identifier.clone())
            };
            assert_eq!(named(&ConnectTarget::Local).as_deref(), Some("42"));
            assert_eq!(named(&ssh()), None);
        });
    });
}
