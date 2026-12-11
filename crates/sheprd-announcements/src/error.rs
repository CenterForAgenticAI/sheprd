/// Why an announcements file cannot be used.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    // keep-sorted start
    #[error("the announcements expired at {expires}")]
    Expired { expires: u64 },
    #[error("the announcements are format {version}; this client reads format 1")]
    FormatVersion { version: u32 },
    #[error("message {index} has an id that is empty, too long, or not [A-Za-z0-9._-]")]
    Id { index: usize },
    #[error("the announcements are not the expected JSON")]
    Json,
    #[error("the file is not Sheprd announcements")]
    Kind,
    #[error("message {index} links somewhere other than https on a Sheprd host")]
    Link { index: usize },
    #[error("the announcements are number {serial}, older than the kept number {kept}")]
    Stale { serial: u64, kept: u64 },
    #[error("message {index}'s {field} is empty, too long, or not printable")]
    Text { index: usize, field: &'static str },
    #[error("the announcements are larger than 64 KiB")]
    TooLarge,
    #[error("the announcements hold more than 32 messages")]
    TooMany,
    #[error("the announcements carry no signature from a known signer")]
    Unsigned,
    #[error("message {index}'s {field} is not a version such as 20261209.1")]
    Version { index: usize, field: &'static str },
    // keep-sorted end
}

pub type Result<T, E = Error> = std::result::Result<T, E>;
