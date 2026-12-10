use super::{programs, selection_from};
use sheprd_chat_protocol::PiProgram;
use std::ffi::OsStr;

#[test]
fn programs_list_the_table_with_the_selection_first() {
    assert_eq!(programs(None), ["pi", "pi-bolt", "pig"]);
    assert_eq!(programs(Some(PiProgram::Pi)), ["pi", "pi-bolt", "pig"]);
    assert_eq!(programs(Some(PiProgram::PiBolt)), ["pi-bolt", "pi", "pig"]);
    assert_eq!(programs(Some(PiProgram::Pig)), ["pig", "pi", "pi-bolt"]);
}

#[test]
fn selection_names_only_known_programs() {
    assert_eq!(
        selection_from(Some(OsStr::new("pi-bolt"))),
        Some(PiProgram::PiBolt)
    );
    assert_eq!(
        selection_from(Some(OsStr::new("pig"))),
        Some(PiProgram::Pig)
    );
    assert_eq!(selection_from(Some(OsStr::new("nope"))), None);
    assert_eq!(selection_from(Some(OsStr::new(""))), None);
    assert_eq!(selection_from(None), None);
}
