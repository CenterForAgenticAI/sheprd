//! The home phones get, as rows for the desktop's Mobile Agent View.

use super::fixtures;
use crate::control::agent_rows::{RowPullRequest, State};
use crate::control::pull_requests::Tone;
use sheprd_client::protocol::AgentStatus;

#[test]
fn rows_say_what_the_phones_home_does() {
    let home = fixtures::home();
    let rows = home.agent_rows();
    assert_eq!(rows.computer, "MacBook Pro");
    let row = |pane: &str| {
        rows.rows
            .iter()
            .find(|row| row.pane == pane)
            .unwrap_or_else(|| panic!("no row for {pane}"))
    };

    let asking = row("p1");
    assert_eq!(asking.state, State::Asking);
    assert_eq!(asking.running, 1);
    assert!(!asking.terminal);
    assert!(asking.preview.is_some(), "the question it waits on");
    assert_eq!(
        asking.pull_request,
        Some(RowPullRequest {
            number: 870,
            tone: Tone::Waiting
        })
    );

    let terminal = row("p2");
    assert!(terminal.terminal);
    assert!(
        terminal
            .preview
            .as_deref()
            .is_some_and(|text| text.contains("Pushed it."))
    );

    let starting = row("p3");
    assert_eq!(starting.title, "Starting");
    assert_eq!(starting.status, AgentStatus::Unknown);
    assert_eq!(starting.preview, None);
}
