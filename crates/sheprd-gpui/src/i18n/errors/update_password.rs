//! A password piped to `sheprd update install --password-stdin`:
//! `error-update-password.ftl`.

use super::Localize;
use crate::{control::update_password::Error, i18n::fl};

impl Localize for Error {
    fn localize(&self) -> String {
        match self {
            // keep-sorted start
            Self::Empty => fl!("error-update-password-empty"),
            Self::Read(_) => fl!("error-update-password-read"),
            Self::Terminal => fl!("error-update-password-terminal"),
            Self::Text => fl!("error-update-password-text"),
            Self::TooLong => fl!("error-update-password-too-long"),
            // keep-sorted end
        }
    }
}
