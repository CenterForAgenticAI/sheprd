use super::*;
use crate::control::protocol::signing::Computer;

#[cfg(unix)]
#[test]
fn a_key_this_computer_was_told_of_is_known() {
    let dir = tempfile::tempdir().unwrap();
    let keys = dir.path().join("signing");
    assert!(!known(&keys).unwrap());
    let file = keys.join(commit_key::RECORD);
    sheprd_client::private_file::prepare(&file).unwrap();
    for (public, expected) in [(Some("ssh-ed25519 AAAA agents"), true), (None, false)] {
        let held = sheprd_client::link::ops::CommitKeyHeld {
            updated_ms: 1,
            public: public.map(Into::into),
            protection: None,
            mode: Default::default(),
        };
        std::fs::write(&file, serde_json::to_vec(&held).unwrap()).unwrap();
        assert_eq!(known(&keys).unwrap(), expected);
    }
    std::fs::write(&file, "not a record").unwrap();
    assert!(known(&keys).is_err());
}

#[test]
fn status_reads_plainly() {
    assert!(text(&Reply::default()).starts_with("No signing key"));
    let computer = |name: &str, state, kept, protection| Computer {
        id: name.into(),
        name: name.into(),
        state,
        kept,
        protection,
    };
    let reply = Reply {
        confirm: false,
        public: Some("ssh-ed25519 AAAA agents".into()),
        computers: vec![
            computer("a", State::Holds, true, Some(Protection::Tpm)),
            computer("b", State::Unreachable, true, None),
            computer("c", State::Unprotected, false, None),
        ],
    };
    assert_eq!(
        text(&reply),
        "ssh-ed25519 AAAA agents\nCommits are signed at once, without asking.\na: has the key, sealed by its TPM\nb: cannot be reached; \
         may still have a key\nc: cannot protect the key, so commits there are unsigned"
    );
}
