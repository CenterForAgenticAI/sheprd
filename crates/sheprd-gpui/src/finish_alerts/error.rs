#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Invalid saved finish alerts")]
    Invalid,
    #[error("Cannot read saved finish alerts: {0}")]
    Json(#[from] serde_json::Error),
}
