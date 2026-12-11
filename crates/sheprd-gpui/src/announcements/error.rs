//! Why Sheprd's announcements show nothing new.

#[derive(Debug, thiserror::Error)]
pub enum Error {
    // keep-sorted start
    #[error("Sheprd's announcements could not be downloaded: {0}")]
    Download(#[source] ureq::Error),
    #[error("Sheprd's announcements are not published.")]
    Missing,
    #[error("Sheprd's announcements were refused: {0}")]
    Refused(#[from] sheprd_announcements::Error),
    // keep-sorted end
}
