use axum::http::StatusCode;

// The paired client sees Display. In particular TOML diagnostics can contain
// whole lines from the private settings file and must stay in the source.
#[derive(Debug, thiserror::Error)]
pub(crate) enum Error {
    // keep-sorted start
    #[error("Too many settings requests. Try again shortly.")]
    Busy,
    #[error("Settings changed on this computer. Reload before making the change again.")]
    Conflict,
    #[error("Remote settings are unavailable in the demo.")]
    Demo,
    #[error("This setting or value is not available.")]
    Invalid,
    #[error("Could not access this computer's settings.")]
    Io(#[from] std::io::Error),
    #[error("Settings are busy. Try again shortly.")]
    Locked(#[from] crate::app::Error),
    #[error("Open Sheprd on the computer to finish migrating its settings.")]
    Migration,
    #[error("Check the settings file on this computer for invalid TOML.")]
    Parse(#[from] toml_edit::TomlError),
    #[error("Could not locate this computer's settings.")]
    Path(#[from] sheprd_client::local_path::PathError),
    #[error("This computer's settings file is too large to edit remotely.")]
    Size,
    #[error("The session has ended.")]
    Unauthorized,
    #[error(
        "Mobile editing requires a regular settings file owned by this account. Check for links or permissions on the computer."
    )]
    Unsafe,
    #[error("The settings request did not finish.")]
    Worker(#[from] tokio::task::JoinError),
    // keep-sorted end
}

impl Error {
    pub(crate) fn status(&self) -> StatusCode {
        match self {
            Self::Busy => StatusCode::TOO_MANY_REQUESTS,
            Self::Conflict => StatusCode::CONFLICT,
            Self::Demo => StatusCode::FORBIDDEN,
            Self::Invalid => StatusCode::BAD_REQUEST,
            Self::Unauthorized => StatusCode::UNAUTHORIZED,
            Self::Locked(_) => StatusCode::LOCKED,
            Self::Migration | Self::Parse(_) | Self::Size | Self::Unsafe => {
                StatusCode::UNPROCESSABLE_ENTITY
            }
            Self::Io(_) | Self::Path(_) | Self::Worker(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }
}
