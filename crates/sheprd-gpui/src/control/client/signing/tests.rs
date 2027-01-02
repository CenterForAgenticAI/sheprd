use super::*;
use crate::control::protocol::signing::Computer;

#[cfg(unix)]
#[test]
fn a_key_this_computer_was_told_of_is_known() {
    use sheprd_client::link::ops::HeldKey;
    let dir = tempfile::tempdir().unwrap();
    let keys = dir.path().join("signing");
    assert!(!known(&keys).unwrap());
    let file = keys.join(commit_key::RECORD);
    sheprd_client::private_file::prepare(&file).unwrap();
    for (public, expected) in [(Some("ssh-ed25519 AAAA agents"), true), (None, false)] {
        let held = sheprd_client::link::ops::CommitKeyHeld {
            updated_ms: 1,
            key: public.map_or(HeldKey::NONE, |public| HeldKey::Known {
                public: public.into(),
            }),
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
    use crate::control::protocol::signing::Device;
    assert!(text(&Reply::default()).starts_with("No signing key"));
    let computer = |name: &str, state, kept, protection| Computer {
        id: name.into(),
        name: name.into(),
        state,
        kept,
        protection,
        unasked: name == "b",
    };
    let reply = Reply {
        approval: Approval::AtOnce,
        public: Some("ssh-ed25519 AAAA agents".into()),
        fingerprint: Some("SHA256:x".into()),
        devices: Vec::new(),
        computers: vec![
            computer("a", State::Holds, true, Some(Protection::Tpm)),
            computer("b", State::Unreachable, true, None),
            computer("c", State::Unprotected, false, None),
        ],
    };
    assert_eq!(
        text(&reply),
        "ssh-ed25519 AAAA agents\nSHA256:x\nCommits are signed at once, without asking.\na: has the key, sealed by its TPM\nb: cannot be reached; \
         may still have a key; has not \
         heard that commits wait, so it signs without asking\nc: cannot protect the key, so commits there are unsigned"
    );
    let reply = Reply {
        approval: Approval::Phone,
        devices: vec![Device {
            name: "iPhone".into(),
            public: "ecdsa AAAA".into(),
            fingerprint: Some("SHA256:y".into()),
        }],
        computers: vec![
            computer("a", State::Phone, false, None),
            computer("b", State::Unreachable, true, None),
            computer("c", State::Phoneless, false, None),
        ],
        ..Reply::default()
    };
    assert_eq!(
        text(&reply),
        "The person signs commits on their phone; without it, a commit fails after 10 minutes.\n\
         iPhone: signs, SHA256:y\na: asks the person's phone\nb: cannot be reached; may still \
         have a key; can sign without the person until its key is removed\nc: has no paired \
         phone that signs, so commits there fail"
    );
}
