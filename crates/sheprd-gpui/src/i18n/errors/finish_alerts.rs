//! `finish_alerts::Error`, from `error-finish-alerts.ftl`.

use super::Localize;
use crate::{finish_alerts::Error, i18n::fl};

impl Localize for Error {
    fn localize(&self) -> String {
        match self {
            Self::Invalid => fl!("error-finish-alerts-invalid"),
            Self::Json(error) => fl!("error-finish-alerts-json", error = error.to_string()),
        }
    }
}
