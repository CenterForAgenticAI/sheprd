//! The Settled Stream's right-click menu stars and unstars an agent.

use super::{data, three_pane::slot_texts};
use crate::luau_window::{Action, action};
use moonframe::moonframe_core::{Roots, Workspace};
use serde_json::json;

/// The Settled Stream over one agent, whose star is `favorite`.
fn stream(favorite: Option<bool>) -> Workspace {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("moonframe/app");
    let mut workspace = Workspace::open(Roots::new([root]), true);
    let mut agent = json!({
        "pane": "p1", "endpoint": "ssh:box", "workspace": "w1",
        "name": "claude", "title": "Fix the rail", "status": "idle",
    });
    if let Some(favorite) = favorite {
        agent["favorite"] = json!(favorite);
    }
    workspace.set_host(
        "sheprd",
        data(&json!({
            "moonframe_layouts": true, "section": false, "sidebar_visible": true,
            "devices": [{"id": "ssh:box", "label": "box", "workspaces": []}],
            "workspaces": [{"id": "w1", "endpoint": "ssh:box", "label": "sheprd"}],
            "agents": [agent],
        })),
    );
    send(
        &mut workspace,
        "shell",
        json!({"set_window_layout": "settled_stream"}),
    );
    send(
        &mut workspace,
        "settled_agents",
        json!({"open_menu": {"key": "ssh:box/p1", "pane": "p1", "endpoint": "ssh:box", "workspace": "w1"}}),
    );
    workspace.take_outbox();
    workspace
}

fn send(workspace: &mut Workspace, to: &str, message: serde_json::Value) {
    workspace.send(to, to, data(&message));
    workspace.flush();
}

#[test]
fn the_menu_stars_or_unstars_the_agent() {
    for (favorite, label, other, pick) in [
        (
            false,
            "Add to Favorites",
            "Remove from Favorites",
            "favorite",
        ),
        (
            true,
            "Remove from Favorites",
            "Add to Favorites",
            "unfavorite",
        ),
    ] {
        let mut workspace = stream(Some(favorite));
        let texts = slot_texts(&workspace, "settled_agents");
        assert!(texts.iter().any(|text| text == label), "{texts:?}");
        assert!(!texts.iter().any(|text| text == other), "{texts:?}");
        send(&mut workspace, "settled_agents", json!({"menu_pick": pick}));
        let asked = workspace
            .take_outbox()
            .into_iter()
            .filter_map(|(_, _, message)| action(&message))
            .collect::<Vec<_>>();
        assert_eq!(
            asked,
            [Action::SetFavorite {
                endpoint: Some("ssh:box".into()),
                pane: "p1".into(),
                favorite: !favorite,
            }]
        );
    }
}

#[test]
fn an_agent_no_star_can_be_kept_for_has_no_favorite_row() {
    let texts = slot_texts(&stream(None), "settled_agents");
    assert!(texts.iter().any(|text| text == "Settle"), "{texts:?}");
    assert!(
        !texts.iter().any(|text| text.ends_with("Favorites")),
        "{texts:?}"
    );
}
