//! `GET /api/v2/roles`: the roles this computer's person can have an agent
//! act in. A phone lists them, and sends the picked one back whole with the
//! chat's `set_role` command.

use super::{ApiError, Device};
use axum::Json;
use serde::Serialize;
use sheprd_chat_protocol::RoleBrief;

#[derive(Serialize)]
pub(super) struct Listed {
    roles: Vec<RoleBrief>,
}

pub(super) async fn get(_device: Device) -> Result<Json<Listed>, ApiError> {
    let kept = tokio::task::spawn_blocking(|| match sheprd_client::roles::dir() {
        Ok(dir) => sheprd_client::roles::list(&dir).roles,
        // Without a configuration directory there are only Sheprd's own.
        Err(_) => sheprd_client::roles::builtins(),
    })
    .await
    .map_err(|_| ApiError::Invalid("the request was interrupted"))?;
    Ok(Json(Listed {
        roles: kept.into_iter().map(|kept| kept.brief).collect(),
    }))
}
