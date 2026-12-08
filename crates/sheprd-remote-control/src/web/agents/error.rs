//! Typed errors for the `/api/v2/agents` remote agent management endpoints.

use axum::http::StatusCode;

#[derive(Debug, thiserror::Error)]
pub(crate) enum Error {
    // keep-sorted start
    #[error("already installing this agent")]
    AlreadyInstalling,
    #[error("this agent cannot be installed automatically on this computer")]
    CannotInstall,
    #[error("agent install and sign-in are disabled in demo mode")]
    DemoMode,
    #[error("invalid authorization code or API key")]
    InvalidCode,
    #[error("no active sign-in flow for this agent")]
    NoActiveAuth,
    #[error("too many agent installs running at once")]
    TooManyInstalls,
    #[error("unknown agent")]
    UnknownAgent,
    #[error("unsupported sign-in method")]
    UnsupportedMethod,
    // keep-sorted end
}

impl Error {
    pub(crate) fn status(&self) -> StatusCode {
        match self {
            Self::AlreadyInstalling | Self::CannotInstall | Self::DemoMode | Self::NoActiveAuth => {
                StatusCode::CONFLICT
            }
            Self::InvalidCode | Self::UnsupportedMethod => StatusCode::BAD_REQUEST,
            Self::TooManyInstalls => StatusCode::TOO_MANY_REQUESTS,
            Self::UnknownAgent => StatusCode::NOT_FOUND,
        }
    }
}
