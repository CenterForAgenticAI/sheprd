//! Why a role's file could not be written, from `error-roles.ftl`.

use super::Localize;
use crate::i18n::fl;
use sheprd_client::roles::{Error, MAX_ROLES};

impl Localize for Error {
    fn localize(&self) -> String {
        match self {
            // keep-sorted start
            Self::Full => fl!("error-roles-full", count = MAX_ROLES),
            Self::Invalid => fl!("error-roles-invalid"),
            Self::Io(error) => fl!("error-roles-io", error = error.to_string()),
            // keep-sorted end
        }
    }
}
