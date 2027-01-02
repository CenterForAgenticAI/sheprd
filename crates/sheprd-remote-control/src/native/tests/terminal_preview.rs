//! A terminal agent's row says what it last said, as its screen showed it,
//! and a phone following home hears when that changes.

use super::*;
use wire::View;

fn agent(home: &Home) -> &model::TerminalAgent {
    home.workspaces[0].terminals[0].agent.as_ref().unwrap()
}

#[tokio::test]
async fn home_sends_a_terminal_agents_preview_when_it_is_read() {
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
            changes: false,
            view: View::Home,
            since: None,
            size: None,
        })
        .await;
    let ServerMessage::Home { home } = session.next().await else {
        panic!("not home");
    };
    assert_eq!(agent(&home).preview, None);
    let wire = serde_json::to_value(agent(&home)).unwrap();
    assert!(wire.get("preview").is_none(), "{wire}");

    state.previews.set_for_tests(HashMap::from([
        ("p2".into(), "Fixed the build.\nPushed it.".into()),
        ("gone".into(), "A pane no tab lists".into()),
    ]));
    let ServerMessage::Home { home } = session.next().await else {
        panic!("not home");
    };
    assert_eq!(
        agent(&home).preview.as_deref(),
        Some("Fixed the build.\nPushed it.")
    );
    let wire = serde_json::to_value(agent(&home)).unwrap();
    assert_eq!(wire["preview"], "Fixed the build.\nPushed it.");
}

#[test]
fn the_desktop_gets_no_preview_read_for_a_phone_that_left() {
    let dir = tempfile::tempdir().unwrap();
    let state = offline(dir.path(), layout(EndpointId::random()));
    state
        .previews
        .set_for_tests(HashMap::from([("p2".into(), "Pushed it.".into())]));
    let preview = || {
        let rows = agent_rows(&state).rows;
        let row = rows.into_iter().find(|row| row.pane == "p2").unwrap();
        assert!(row.terminal);
        row.preview
    };
    assert_eq!(preview(), None, "no phone has the screens read");
    state.connected().insert(DeviceId("phone".into()), 1);
    assert_eq!(preview().as_deref(), Some("Pushed it."));
}
