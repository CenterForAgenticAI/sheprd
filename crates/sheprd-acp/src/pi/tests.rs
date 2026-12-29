#![allow(clippy::unwrap_used)]

#[cfg(unix)]
use super::installed;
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

#[cfg(unix)]
#[test]
fn the_installed_program_is_the_one_that_starts() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = tempfile::tempdir().unwrap();
    let path = Some(dir.path().as_os_str());
    assert_eq!(installed(None, path), None);
    for name in ["pi-bolt", "pig"] {
        let program = dir.path().join(name);
        std::fs::write(&program, "").unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    assert_eq!(installed(None, path), Some(PiProgram::PiBolt));
    assert_eq!(installed(Some(PiProgram::Pig), path), Some(PiProgram::Pig));
    // A choice that is not installed falls through, and what runs is named.
    assert_eq!(
        installed(Some(PiProgram::Pi), path),
        Some(PiProgram::PiBolt)
    );
}
