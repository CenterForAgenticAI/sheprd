#![allow(clippy::unwrap_used)]

// Not a glob: `gpui::test` would shadow the standard `#[test]`.
use super::{AgentChoice, AgentKind, BTreeMap, Chats};
use sheprd_chat_protocol::Agent;

fn allowing(agents: Vec<Agent>) -> Chats {
    Chats {
        program: "/app/herdr-acp".into(),
        choice: AgentChoice::Open,
        env: BTreeMap::from([("A".to_owned(), "1".to_owned())]),
        agents,
    }
}

#[test]
fn a_chat_runs_the_agents_own_chat_when_allowed() {
    let chats = allowing(vec![Agent::Claude, Agent::Codex]);
    assert_eq!(
        chats.chat(AgentKind::Claude).unwrap().argv,
        ["env", "A=1", "/app/herdr-acp", "--choose", "claude"]
    );
    // Not one `[chat] agents` leaves out, nor an agent without a chat.
    assert!(chats.chat(AgentKind::Pi).is_none());
    assert!(allowing(Vec::new()).chat(AgentKind::Claude).is_none());
}
