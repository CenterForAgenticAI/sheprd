use std::io;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("display stream I/O failed")]
    Io(#[from] io::Error),
    #[error("display capture refused ({code}): {message}")]
    Refusal { code: &'static str, message: String },
    #[error("could not encode display frame")]
    Encode(String),
    #[error("could not decode display capture: {0}")]
    Decode(String),
    #[error("could not serialize display reply")]
    Json(#[from] serde_json::Error),
}

impl Error {
    pub(crate) fn refusal(code: &'static str, message: impl Into<String>) -> Self {
        Self::Refusal {
            code,
            message: message.into(),
        }
    }

    pub(crate) fn refusal_code(&self) -> &'static str {
        match self {
            Self::Refusal { code, .. } => code,
            _ => "failed",
        }
    }
}
