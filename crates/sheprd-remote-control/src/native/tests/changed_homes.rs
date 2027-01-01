//! `home_changes`: after the first home, a phone that asks for them gets
//! only the workspaces that changed, and every workspace's id in order.

use super::*;
use crate::control::{
    Response,
    labels::{Edit, Target},
};
use fixtures::{check, home};
use model::Home;
use wire::View;

/// What a phone does with `message`: the whole home it makes of `held`.
fn apply(held: &Home, message: ServerMessage) -> Home {
    match message {
        ServerMessage::Home { home } => home,
        ServerMessage::HomeChanges { mut home, order } => {
            let changed = std::mem::take(&mut home.workspaces);
            home.workspaces = order
                .iter()
                .map(|id| {
                    changed
                        .iter()
                        .chain(&held.workspaces)
                        .find(|workspace| &workspace.id == id)
                        .unwrap()
                        .clone()
                })
                .collect();
            home
        }
        other => panic!("not a home: {other:?}"),
    }
}

/// The fixture home with its second workspace renamed and one more agent
/// waiting.
fn renamed() -> Home {
    let mut current = home();
    current.workspaces[1].label = "moltis (renamed)".into();
    current.waiting += 1;
    current
}

#[test]
fn a_phone_without_a_home_gets_the_whole_home() {
    let current = home();
    assert_eq!(
        home_changes::message(None, &current),
        ServerMessage::Home { home: current }
    );
}

#[test]
fn only_the_workspaces_that_changed_go_out() {
    let before = home();
    let current = renamed();
    let message = home_changes::message(Some(&before), &current);
    let ServerMessage::HomeChanges {
        home: changes,
        order,
    } = &message
    else {
        panic!("not changes: {message:?}");
    };
    assert_eq!(order, &["w1", "w2", "w3"]);
    assert_eq!(changes.workspaces, [current.workspaces[1].clone()]);
    assert_eq!(changes.waiting, current.waiting);
    assert_eq!(apply(&before, message), current);
}

/// A change outside the workspaces, such as the computer's load, sends
/// no workspace at all.
#[test]
fn a_change_outside_the_workspaces_sends_none() {
    let before = home();
    let mut current = home();
    current.waiting += 1;
    let message = home_changes::message(Some(&before), &current);
    let ServerMessage::HomeChanges { home: changes, .. } = &message else {
        panic!("not changes: {message:?}");
    };
    assert!(changes.workspaces.is_empty());
    assert_eq!(apply(&before, message), current);
}

#[test]
fn workspaces_added_removed_and_moved_arrive_in_order() {
    let before = home();
    let mut current = home();
    let mut added = current.workspaces[0].clone();
    added.id = "w4".into();
    current.workspaces.remove(1);
    current.workspaces.reverse();
    current.workspaces.push(added.clone());
    let message = home_changes::message(Some(&before), &current);
    let ServerMessage::HomeChanges {
        home: changes,
        order,
    } = &message
    else {
        panic!("not changes: {message:?}");
    };
    assert_eq!(order, &["w3", "w1", "w4"]);
    assert_eq!(changes.workspaces, [added]);
    assert_eq!(apply(&before, message), current);
}

/// A phone matches workspaces by id, so ids that repeat need a whole home.
#[test]
fn a_repeated_workspace_id_sends_the_whole_home() {
    let mut repeated = home();
    repeated.workspaces[2].id = "w1".into();
    let current = renamed();
    assert!(matches!(
        home_changes::message(Some(&repeated), &current),
        ServerMessage::Home { .. }
    ));
    assert!(matches!(
        home_changes::message(Some(&current), &repeated),
        ServerMessage::Home { .. }
    ));
}

#[test]
fn home_changes_match_the_swift_fixtures() {
    check(
        "home_changes",
        &home_changes::message(Some(&home()), &renamed()),
    );
    check(
        "subscribe_home_changes",
        &ClientMessage::Subscribe {
            background: false,
            drafts: false,
            auth: false,
            roles: false,
            time_limits: false,
            rail: false,
            changes: true,
            view: View::Home,
            since: None,
            size: None,
        },
    );
}

/// Over a live session: a whole home first, then only what changed, and a
/// phone that did not ask keeps getting whole homes.
#[tokio::test]
async fn a_subscription_with_changes_gets_a_home_then_its_changes() {
    for changes in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let state = offline(dir.path(), layout(EndpointId::random()));
        let mut session = Session::start(state.clone());
        session
            .send(ClientMessage::Subscribe {
                background: false,
                drafts: false,
                auth: false,
                roles: false,
                time_limits: false,
                rail: false,
                changes,
                view: View::Home,
                since: None,
                size: None,
            })
            .await;
        let ServerMessage::Home { home: first } = session.next().await else {
            panic!("expected home")
        };
        let stop = tokio::sync::watch::channel(false).0;
        let response = crate::server::answer_for_tests(
            &state,
            &stop,
            crate::control::Request::Labels {
                target: Target::Pane("p1".into()),
                worktree: true,
                edit: Edit::Add("Release".into()),
            },
        );
        assert!(matches!(response, Response::Labels { .. }));
        let message = session.next().await;
        assert_eq!(
            matches!(message, ServerMessage::HomeChanges { .. }),
            changes,
            "{message:?}"
        );
        let updated = apply(&first, message);
        assert_eq!(updated.workspaces[0].labels, ["Release"]);
        assert_eq!(updated.workspaces.len(), first.workspaces.len());
    }
}
