//! New workspaces and chats: what the forms offer, and the checks made
//! before anything is created.

use super::*;
use crate::native::create::{CreatedWorkspace, NewOptions};
use crate::web::tests::{post, send, signed_in};
use axum::{
    body::Body,
    http::{Request, StatusCode, header},
};
use serde_json::json;
use sheprd_chat_protocol::MAX_PROMPT_SIZE;

/// A state whose one workspace sits in `root/app`, beside `root/lib`.
fn with_folders(dir: &std::path::Path) -> (Shared, String, String) {
    let root = dir.join("code");
    for name in ["app", "lib", ".hidden"] {
        std::fs::create_dir_all(root.join(name)).unwrap();
    }
    let app = root.join("app").to_str().unwrap().to_owned();
    let mut layout = layout(EndpointId::random());
    layout.workspaces[0].cwd = app.clone();
    let state = offline(&dir.join("state"), layout);
    (state, app, root.to_str().unwrap().to_owned())
}

fn authorized(mut request: Request<Body>, token: &str) -> Request<Body> {
    request.headers_mut().insert(
        header::AUTHORIZATION,
        format!("Bearer {token}").parse().unwrap(),
    );
    request
}

#[tokio::test]
async fn the_form_offers_every_agent_and_the_folders_beside_workspaces() {
    let dir = tempfile::tempdir().unwrap();
    let (state, app, root) = with_folders(dir.path());
    let (_, token) = signed_in(&state, 7);
    let request = Request::get("/api/v2/new").body(Body::empty()).unwrap();
    let (status, _, body) = send(&state, authorized(request, &token)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let options: NewOptions = serde_json::from_str(&body).unwrap();
    let ids: Vec<&str> = options
        .agents
        .iter()
        .map(|agent| agent.id.as_str())
        .collect();
    let expected: Vec<&str> = sheprd_chat_protocol::Agent::ALL
        .iter()
        .map(|agent| agent.name())
        .collect();
    assert_eq!(ids, expected);
    assert_eq!(options.recent, vec![app.clone()]);
    // The usual project folders in the real home folder may be roots too.
    let beside = options
        .roots
        .iter()
        .find(|offered| offered.path == root)
        .expect("the workspace's parent is a root");
    assert!(beside.folders.contains(&app));
    assert!(
        !beside
            .folders
            .iter()
            .any(|folder| folder.ends_with(".hidden"))
    );
}

#[tokio::test]
async fn creating_needs_a_session() {
    let dir = tempfile::tempdir().unwrap();
    let (state, app, _) = with_folders(dir.path());
    for request in [
        post("/api/v2/workspaces", json!({"cwd": app, "agent": "claude"})),
        post("/api/v2/workspaces/w1/chats", json!({"agent": "claude"})),
        Request::get("/api/v2/new").body(Body::empty()).unwrap(),
    ] {
        let (status, _, _) = send(&state, request).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }
}

#[tokio::test]
async fn a_workspace_request_is_checked_before_anything_is_created() {
    let dir = tempfile::tempdir().unwrap();
    let (state, app, root) = with_folders(dir.path());
    let (_, token) = signed_in(&state, 7);
    let long = "x".repeat(MAX_PROMPT_SIZE + 1);
    for (body, error) in [
        (json!({"cwd": app, "agent": "nope"}), "unknown agent"),
        (
            json!({"cwd": format!("{root}/../etc"), "agent": "claude"}),
            "that is not a folder you can start a workspace in",
        ),
        (
            json!({"cwd": app, "agent": "claude", "branch": "a..b"}),
            "that is not a valid branch name",
        ),
        (
            json!({"cwd": app, "agent": "claude", "prompt": long}),
            "the prompt is too long",
        ),
    ] {
        let request = authorized(post("/api/v2/workspaces", body), &token);
        let (status, _, answer) = send(&state, request).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{answer}");
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&answer).unwrap()["error"],
            error
        );
    }
    // A valid request reaches the hub, which has no Herdr behind it here.
    let request = authorized(
        post(
            "/api/v2/workspaces",
            json!({"cwd": app, "agent": "claude", "branch": "feat/x", "prompt": "Hi"}),
        ),
        &token,
    );
    let (status, _, _) = send(&state, request).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
}

#[tokio::test]
async fn a_workspace_in_no_project_starts_in_the_home_folder() {
    let Some(home) = sheprd_client::local_path::home_dir()
        .filter(|home| home.is_absolute())
        .and_then(|home| home.to_str().map(str::to_owned))
    else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let (state, _, _) = with_folders(dir.path());
    let (_, token) = signed_in(&state, 7);
    let request = Request::get("/api/v2/new").body(Body::empty()).unwrap();
    let (status, _, body) = send(&state, authorized(request, &token)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let options: NewOptions = serde_json::from_str(&body).unwrap();
    assert_eq!(options.home.as_deref(), Some(home.as_str()));
    // Past the folder check, to the hub, which has no Herdr behind it here;
    // a folder inside home is still refused.
    for (cwd, status) in [
        (home.clone(), StatusCode::SERVICE_UNAVAILABLE),
        (format!("{home}/.ssh"), StatusCode::BAD_REQUEST),
    ] {
        let request = authorized(
            post("/api/v2/workspaces", json!({"cwd": cwd, "agent": "claude"})),
            &token,
        );
        let (answer, _, body) = send(&state, request).await;
        assert_eq!(answer, status, "{cwd}: {body}");
    }
}

#[tokio::test]
async fn a_chat_request_is_checked_before_anything_is_created() {
    let dir = tempfile::tempdir().unwrap();
    let (state, _, _) = with_folders(dir.path());
    let (_, token) = signed_in(&state, 7);
    let long = "x".repeat(MAX_PROMPT_SIZE + 1);
    for body in [
        json!({"agent": "nope"}),
        json!({"agent": "claude", "prompt": long}),
    ] {
        let request = authorized(post("/api/v2/workspaces/w1/chats", body), &token);
        let (status, _, answer) = send(&state, request).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{answer}");
    }
    let request = authorized(
        post("/api/v2/workspaces/w1/chats", json!({"agent": "codex"})),
        &token,
    );
    let (status, _, _) = send(&state, request).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
}

#[test]
fn the_forms_json_matches_the_fixtures() {
    fixtures::check(
        "new",
        &NewOptions::new(
            sheprd_chat_protocol::Agent::ALL,
            crate::web::Folders {
                home: Some("/Users/me".into()),
                recent: vec!["/Users/me/code/herdr-gpui".into()],
                roots: vec![(
                    "/Users/me/code".into(),
                    vec![
                        "/Users/me/code/herdr-gpui".into(),
                        "/Users/me/code/moltis".into(),
                    ],
                )],
            },
        ),
    );
    fixtures::check(
        "created",
        &CreatedWorkspace {
            pane: Some("p7".into()),
            prompted: true,
            started: true,
            workspace: "w3".into(),
        },
    );
}

#[test]
fn the_sources_json_matches_the_fixture() {
    use crate::native::create::sources::{Listed, Repository, Sources};
    fixtures::check(
        "new_sources",
        &Sources {
            branches: vec!["fix-menus".into(), "release/2".into()],
            checkouts: vec![
                Listed {
                    path: "/Users/me/.herdr/worktrees/app/side".into(),
                    branch: Some("side".into()),
                },
                Listed {
                    path: "/Users/me/.herdr/worktrees/app/bisect".into(),
                    branch: None,
                },
            ],
            repository: Some(Repository {
                host: "github.com".into(),
                owner: "acme".into(),
                repo: "app".into(),
            }),
        },
    );
}

#[tokio::test]
async fn a_background_creation_is_checked_at_once_then_followed() {
    let dir = tempfile::tempdir().unwrap();
    let (state, app, _) = with_folders(dir.path());
    let (_, token) = signed_in(&state, 7);
    // Refused while the form is still open, as the waiting route is.
    let request = authorized(
        post(
            "/api/v2/creations",
            json!({"cwd": app, "agent": "claude", "branch": "a..b"}),
        ),
        &token,
    );
    let (status, _, answer) = send(&state, request).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{answer}");
    // Accepted at once, it then fails at the hub, which has no Herdr here.
    let request = authorized(
        post(
            "/api/v2/creations",
            json!({"cwd": app, "agent": "claude", "branch": "feat/x"}),
        ),
        &token,
    );
    let (status, _, answer) = send(&state, request).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{answer}");
    let accepted: serde_json::Value = serde_json::from_str(&answer).unwrap();
    assert_eq!(accepted["step"], "checking_out");
    let path = format!("/api/v2/creations/{}", accepted["id"].as_str().unwrap());
    let mut last = serde_json::Value::Null;
    for _ in 0..200 {
        let request = Request::get(&path).body(Body::empty()).unwrap();
        let (status, _, body) = send(&state, authorized(request, &token)).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        last = serde_json::from_str(&body).unwrap();
        if last["step"] == "failed" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(last["step"], "failed", "{last}");
    assert!(
        last["error"]
            .as_str()
            .is_some_and(|error| !error.is_empty())
    );
    // Another phone does not see it.
    let (_, other) = signed_in(&state, 8);
    let request = Request::get(&path).body(Body::empty()).unwrap();
    let (status, _, _) = send(&state, authorized(request, &other)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[test]
fn the_creation_status_json_matches_the_fixture() {
    use crate::native::create::creations::{Status, Step};
    fixtures::check(
        "creation_status",
        &[
            Status {
                step: Step::CheckingOut,
                elapsed_ms: 4_200,
                created: None,
                error: None,
            },
            Status {
                step: Step::Done,
                elapsed_ms: 9_100,
                created: Some(CreatedWorkspace {
                    pane: Some("p7".into()),
                    prompted: true,
                    started: true,
                    workspace: "w3".into(),
                }),
                error: None,
            },
            Status {
                step: Step::Failed,
                elapsed_ms: 1_300,
                created: None,
                error: Some("that branch is checked out elsewhere".into()),
            },
        ],
    );
}
