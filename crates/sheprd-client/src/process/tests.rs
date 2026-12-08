use super::*;

#[test]
fn commands_keep_their_program() {
    assert_eq!(new_command("git").get_program(), "git");
}

#[test]
fn a_sealed_process_starts_only_what_it_allows() {
    let own = PathBuf::from("/Applications/Sheprd.app/Contents/MacOS/sheprd");
    let allowed = [own.clone()];
    assert_eq!(sealed(own.as_os_str(), Some(&allowed)), own.as_os_str());
    assert_eq!(sealed(OsStr::new("git"), Some(&allowed)), SEALED_OUT);
    assert_eq!(sealed(OsStr::new("git"), None), "git");
    // The stand-in fails to start, as a missing tool does.
    #[allow(clippy::disallowed_methods)]
    let started = Command::new(SEALED_OUT).status();
    assert!(started.is_err());
}
