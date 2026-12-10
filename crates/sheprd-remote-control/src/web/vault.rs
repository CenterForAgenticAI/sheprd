//! The vault's routes (`crate::vault`): what agents on this computer ask
//! for, and a phone's answers. Bodies hold secrets, so they are never
//! logged, and one that does not parse is refused without saying why, as
//! the parser's words may quote it.

use super::{ApiError, Device, Shared, TypedFrom};
use crate::{
    control::vault::{
        Deliver, DeliverReceipts, HeldList, MAX_ITEMS, Remove, RemoveReceipts, Requests,
    },
    vault,
};
use axum::{Json, body::Bytes, extract::State};
use serde::de::DeserializeOwned;
use sheprd_chat_protocol::Command;

pub(super) async fn requests(
    State(state): State<Shared>,
    _device: Device,
) -> Result<Json<Requests>, ApiError> {
    let requests = blocking(move || {
        vault::pending(&state)
            .into_iter()
            .map(|pending| pending.wire)
            .collect()
    })
    .await?;
    Ok(Json(Requests { requests }))
}

pub(super) async fn deliver(
    State(state): State<Shared>,
    device: Device,
    TypedFrom(origin): TypedFrom,
    body: Bytes,
) -> Result<Json<DeliverReceipts>, ApiError> {
    let Deliver { items } = parse(&body)?;
    check_count(items.len())?;
    drop(body);
    let origin = TypedFrom::prompt(origin, None, &device.0);
    let runtime = tokio::runtime::Handle::current();
    // All of it runs to its end once started, even if the phone hangs up:
    // a value written is always recorded, and its agent told.
    let receipts = blocking(move || {
        let (receipts, notes) = vault::deliver(&state, &device.0, items);
        for note in notes {
            let (state, origin) = (state.clone(), origin.clone());
            runtime.spawn(async move {
                let prompt = Command::Prompt {
                    text: note.text,
                    attachments: Vec::new(),
                    origin: Some(origin),
                };
                match state.hub.command(&note.pane, prompt).await {
                    Ok(None) => {}
                    Ok(Some(rejection)) => {
                        tracing::warn!(%rejection, "a chat refused its secret's receipt");
                    }
                    Err(error) => {
                        tracing::warn!(%error, "could not tell a chat its secret was written");
                    }
                }
            });
        }
        receipts
    })
    .await?;
    Ok(Json(DeliverReceipts { receipts }))
}

pub(super) async fn remove(
    State(state): State<Shared>,
    device: Device,
    body: Bytes,
) -> Result<Json<RemoveReceipts>, ApiError> {
    let Remove { items } = parse(&body)?;
    check_count(items.len())?;
    let receipts = blocking(move || vault::remove(&state, &device.0, items)).await??;
    Ok(Json(RemoveReceipts { receipts }))
}

pub(super) async fn held(
    State(state): State<Shared>,
    device: Device,
) -> Result<Json<HeldList>, ApiError> {
    let held = blocking(move || vault::held(&state, &device.0)).await??;
    Ok(Json(HeldList { held }))
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, ApiError> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|_| ApiError::Invalid("the request was interrupted"))
}

fn parse<T: DeserializeOwned>(body: &[u8]) -> Result<T, ApiError> {
    serde_json::from_slice(body).map_err(|_| ApiError::Invalid("that is not a vault request"))
}

fn check_count(items: usize) -> Result<(), ApiError> {
    if (1..=MAX_ITEMS).contains(&items) {
        Ok(())
    } else {
        Err(ApiError::Invalid("send between 1 and 16 secrets"))
    }
}
