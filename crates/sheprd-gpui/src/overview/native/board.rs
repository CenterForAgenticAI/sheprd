//! The Overview's board over chats that started each other: a lead chat and
//! the six it split its work over.

use super::{agent, make_snapshot, ws};
use crate::SheprdWindow;
use sheprd_client::protocol::AgentStatus;
use std::sync::Arc;

pub(super) fn seed(view: &mut SheprdWindow) -> anyhow::Result<()> {
    use AgentStatus::{Blocked, Done, Working};
    // i18n: data
    let chats = [
        (
            "lead",
            "Billing export", // i18n: data
            "main",
            "Landing the open chats", // i18n: data
            Working,
        ),
        (
            "board-0",
            "Import invoices", // i18n: data
            "feat/import-invoices",
            "Waiting for an answer", // i18n: data
            Blocked,
        ),
        (
            "board-1",
            "PDF export",
            "feat/pdf-export",
            "Ready for review", // i18n: data
            Done,
        ),
        (
            "board-2",
            "Dark theme", // i18n: data
            "feat/dark-theme",
            "Says it is finished", // i18n: data
            Done,
        ),
        (
            "board-3",
            "Search page", // i18n: data
            "feat/search",
            "cargo test search", // i18n: data
            Working,
        ),
        (
            "board-4",
            "CSV writer",
            "feat/csv-writer",
            "Merged #412", // i18n: data
            Done,
        ),
        ("board-5", "Schema", "feat/schema", "Merged #409", Done), // i18n: data
    ];
    let spaces = chats
        .iter()
        .map(|(pane, _, branch, _, status)| {
            let folder = format!("/Users/dev/wt/ledger-{pane}"); // i18n: data
            ws(
                pane,
                "ledger",
                &folder,
                branch,
                *branch != "main",
                None,
                *status,
            )
        })
        .collect();
    let agents = chats
        .iter()
        .map(|(pane, title, _, doing, status)| agent(pane, pane, "claude", title, doing, *status))
        .collect();
    let snapshot = make_snapshot("boot-board", spaces, agents);
    view.live.snapshot = Some(Arc::new(snapshot));
    view.endpoints.truncate(1);
    view.overview.board = true;
    view.overview.inspected = None;
    view.overview.excerpts.clear();
    crate::chat::preview::seed_overview_board(view, "lead")
}
