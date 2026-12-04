//! `[updates]`: how and which published releases the in-app updater installs.
pub use crate::updater::UpdateChannel;
use serde::Deserialize;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct UpdatesConfig {
    pub auto_update: bool,
    pub channel: UpdateChannel,
}

impl Default for UpdatesConfig {
    fn default() -> Self {
        Self {
            auto_update: true,
            channel: UpdateChannel::default(),
        }
    }
}
