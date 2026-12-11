use super::*;
use crate::sidebar::{SpacePull, layout_tests::snapshot};

#[test]
fn every_space_and_agent_gets_a_line_with_its_link() {
    let snapshot = snapshot(6);
    let mut session = crate::session_model::of_snapshot(&snapshot);
    session.workspaces.truncate(2);
    let (first, second) = (
        session.workspaces[0].id.clone(),
        session.workspaces[1].id.clone(),
    );
    session.workspaces[0].label = "Landing page".into();
    session.workspaces[0].branch = Some("feat/analytics".into());
    session.workspaces[0].cwd = "/src/site".into();
    session.workspaces[0].keeper = Keeper::App;
    session.agents.truncate(1);
    session.agents[0].workspace.clone_from(&first);
    session.agents[0].name = "Count visits".into();
    session.agents[0].identity = Some("claude".into());
    session.agents[0].pane = "t7".into();
    session.agents[0].status = AgentStatus::Blocked;
    let pulls = SpacePulls::from([(
        first.clone(),
        vec![SpacePull {
            number: 2206,
            title: "Add analytics".into(),
        }],
    )]);
    let lines = places(&session, &pulls, ("ssh:studio", "studio"), |id| {
        id == second
    });
    assert_eq!(
        lines[0],
        format!(
            "- space Landing page · branch feat/analytics · PR #2206 Add analytics · \
             /src/site · studio · sheprd://workspace/{first}?on=ssh:studio"
        )
    );
    assert_eq!(
        lines[1],
        "- Count visits · claude · needs the person · space Landing page · studio · \
         sheprd://chat/core:t7?on=ssh:studio"
    );
    assert!(
        lines[2].contains(" · closed · sheprd://workspace/"),
        "{}",
        lines[2]
    );
}
