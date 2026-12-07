//! `GET /api/v2/load/history?range=24h|7d|30d|90d`: this computer's busy
//! CPU and memory peaks over the range (`load::history`), for the
//! computer's page on a phone.

use super::{Device, Shared};
use crate::load::history::{Range, View};
use axum::{
    Json,
    extract::{Query, State},
};
use serde::Deserialize;
use std::time::SystemTime;

#[derive(Deserialize)]
pub(super) struct Asked {
    range: Range,
}

pub(super) async fn get(
    State(state): State<Shared>,
    _device: Device,
    Query(asked): Query<Asked>,
) -> Json<View> {
    Json(state.load_history.view(asked.range, SystemTime::now()))
}
