use super::*;
use crate::chat::fork::Error;
use sheprd_chat_protocol::thread::{self, continuation::excerpt};

#[test]
fn selection_refusal_and_io_failures_have_distinct_exit_codes() {
    assert_eq!(
        fork_code(&Error::Excerpt(excerpt::Error::Missing)),
        ErrorCode::NotFound
    );
    for error in [
        excerpt::Error::Trimmed,
        excerpt::Error::Guest,
        excerpt::Error::Empty,
        excerpt::Error::Unverified,
    ] {
        assert_eq!(fork_code(&Error::Excerpt(error)), ErrorCode::Unsupported);
    }
    assert_eq!(fork_code(&Error::Unsupported), ErrorCode::Unsupported);
    let read = excerpt::Error::Read(thread::Error::TranscriptSize);
    assert_eq!(fork_code(&Error::Excerpt(read)), ErrorCode::Failed);
}
