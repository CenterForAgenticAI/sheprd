//! What a person, or an agent asking for them, reads when work stays.

use super::Stay;
use crate::i18n::{errors::Localize, fl};

impl Localize for Stay {
    fn localize(&self) -> String {
        match self {
            Self::Off => fl!("teleport-stay-off"),
            Self::NotAnswered { host, .. } => {
                fl!("teleport-stay-not-answered", host = host.as_str())
            }
            Self::HistoryUnavailable => fl!("teleport-stay-history"),
            Self::Unnamed => fl!("teleport-stay-unnamed"),
            Self::Cooldown { minutes_left } => {
                fl!("teleport-stay-cooldown", minutes = *minutes_left)
            }
            Self::DailyLimit { moves } => fl!("teleport-stay-daily-limit", moves = *moves),
            Self::SourceUnknown => fl!("teleport-stay-source-unknown"),
            Self::SourceNotBusy => fl!("teleport-stay-source-not-busy"),
            Self::NoAllowedHost => fl!("teleport-stay-no-allowed-host"),
            Self::TargetUnknown => fl!("teleport-stay-target-unknown"),
            Self::NoClearGain => fl!("teleport-stay-no-clear-gain"),
            Self::WouldReturn { host } => fl!("teleport-stay-would-return", host = host.as_str()),
            Self::HostTaken { host } => fl!("teleport-stay-host-taken", host = host.as_str()),
        }
    }
}
