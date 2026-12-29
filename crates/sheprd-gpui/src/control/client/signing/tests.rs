use super::*;
use crate::control::protocol::signing::Computer;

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
        public: Some("ssh-ed25519 AAAA agents".into()),
        computers: vec![
            computer("a", State::Holds, true, Some(Protection::Tpm)),
            computer("b", State::Unreachable, true, None),
            computer("c", State::Unprotected, false, None),
        ],
    };
    assert_eq!(
        text(&reply),
        "ssh-ed25519 AAAA agents\na: has the key, sealed by its TPM\nb: cannot be reached; \
         may still have a key\nc: cannot protect the key, so commits there are unsigned"
    );
}
