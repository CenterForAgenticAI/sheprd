use std::{io, path::PathBuf};

/// Why a list of apps in `apns/config.json` cannot be served. Apps count
/// from 1, in the order the list gives them.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    // keep-sorted start
    #[error("app {app} in the APNs config is not valid")]
    App {
        app: usize,
        #[source]
        source: sheprd_apns::Error,
    },
    #[error("the APNs config lists {count} apps, and a relay serves 1 to {max}", max = super::MAX_APPS)]
    Count { count: usize },
    #[error("app {app} in the APNs config repeats an earlier app's team and topic")]
    Duplicate { app: usize },
    #[error("app {app} in the APNs config is for another APNs environment than the first")]
    Environment { app: usize },
    #[error("{} is not a valid APNs app list", path.display())]
    Format {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
    #[error("app {app} in the APNs config must name its key_file in apns/ by its file name")]
    KeyFile { app: usize },
    #[error("could not read the APNs config {}", path.display())]
    Read {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error(
        "app {app} in the APNs config uses an earlier app's key_file with another team_id or key_id"
    )]
    SharedKey { app: usize },
    // keep-sorted end
}
