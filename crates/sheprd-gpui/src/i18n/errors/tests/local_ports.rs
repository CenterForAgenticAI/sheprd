use super::*;
use crate::local_ports::Error;

#[test]
fn every_local_ports_variant_has_a_message() {
    assert_localized(&[
        Error::Busy,
        Error::Scan(std::io::Error::other("Operation not permitted")),
        Error::Stopped,
        Error::Unsupported,
        Error::Worker(std::io::Error::other("disk on fire")),
    ]);
}
