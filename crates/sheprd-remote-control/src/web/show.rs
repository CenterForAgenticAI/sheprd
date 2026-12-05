//! `POST /api/v2/chat/{pane}/show`: a phone near this computer asks Sheprd
//! to show the chat its person is reading, in front, as a click on its row
//! in the agents panel would. Sheprd alone draws its windows, so the ask
//! waits in the daemon's mailbox (`native::changes`) for Sheprd to take.
//!
//! A phone that asks on its own, as its person sat down (`automatic`), is
//! obeyed only while this computer marks that device near, which needs
//! input here lately (`docs/ios-app-plan.md`, "Presence, exactly"): an
//! empty room never has a window brought forward.

use super::{ApiError, Device, Shared, workspace::herdr_close_target};
use crate::{
    control::layout::{self, Op},
    hub::{Keeper, split_workspace_id},
    native::changes::{Error, LAYOUT_WAIT},
};
use axum::{
    Json,
    extract::{Path, State},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::Instant;

/// The request's body; a phone may send none.
#[derive(Debug, Default, Deserialize)]
pub(super) struct Show {
    /// The phone asks on its own, not at its person's tap.
    #[serde(default)]
    automatic: bool,
}

pub(super) async fn show(
    State(state): State<Shared>,
    Device(device): Device,
    Path(pane): Path<String>,
    body: Option<Json<Show>>,
) -> Result<Json<Value>, ApiError> {
    let automatic = body.is_some_and(|Json(show)| show.automatic);
    if automatic && !state.near().is_near(&device, super::now_ms()) {
        return Err(Error::Away.into());
    }
    let (tab, session) = {
        let layout = state.hub.layout();
        layout
            .chat(&pane)
            .map(|(workspace, chat)| (chat.tab.clone(), workspace.session.clone()))
            .or_else(|| {
                layout
                    .terminal(&pane)
                    .map(|(workspace, terminal)| (terminal.tab.clone(), workspace.session.clone()))
            })
            .ok_or(ApiError::NotFound)?
    };
    let (desktop_tab, terminal, op) = match state.hub.core_keeper(&tab, &pane)? {
        Some(Keeper::Saved { tab, terminal }) => {
            let desktop_tab = state
                .hub
                .desktop_tab(&tab, &terminal)
                .ok_or(Error::Layout(layout::Failure::Gone))?;
            (desktop_tab, terminal, Op::Show)
        }
        // A tab this daemon keeps has no Sheprd window to show it.
        Some(Keeper::Own(_)) => return Err(Error::Layout(layout::Failure::Gone).into()),
        None => {
            let target = herdr_close_target(&state.hub.workspace_target(session.as_deref()))
                .ok_or(Error::Layout(layout::Failure::Refused))?;
            let (_, pane) = split_workspace_id(&pane);
            let op = Op::ShowHerdrPane {
                pane: pane.to_owned(),
                target,
            };
            (0, String::new(), op)
        }
    };
    let mut pending = state
        .changes
        .ask_layout(desktop_tab, terminal, op, Instant::now())
        .map_err(ApiError::from)?;
    match tokio::time::timeout(LAYOUT_WAIT, pending.answer()).await {
        Ok(Some(layout::Answer::Done)) => Ok(Json(json!({}))),
        Ok(Some(layout::Answer::Failed(failure))) => Err(Error::Layout(failure).into()),
        Ok(Some(layout::Answer::Split(_))) => Err(Error::Layout(layout::Failure::Refused).into()),
        Ok(None) | Err(_) => Err(Error::TimedOut.into()),
    }
}
