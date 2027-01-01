use super::*;

fn signing(dir: &Path) -> Option<Signing> {
    Signing::at(&dir.join("bin"), dir.join("remote"))
}

#[test]
fn only_an_enrolled_device_changes_git() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(signing(dir.path()), None);
    std::fs::create_dir_all(dir.path().join("remote/signing")).unwrap();
    std::fs::write(dir.path().join("remote/signing/keys.json"), "{}").unwrap();
    assert_eq!(signing(dir.path()), None, "no helper to run");
    std::fs::create_dir(dir.path().join("bin")).unwrap();
    std::fs::write(dir.path().join("bin").join(HELPER), "").unwrap();
    assert!(signing(dir.path()).is_some());
}

#[test]
fn git_reads_the_settings_after_those_it_was_given() {
    let signing = Signing {
        helper: "/My Apps/it's/sheprd-remote-control".into(),
        state: "/s".into(),
        by: By::Device,
        every: false,
    };
    let read = |name: &str| {
        let output = sheprd_client::new_command("git")
            .args(["config", "--get", name])
            .envs(signing.env(Some("'a.b=c d'".into())))
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .output()
            .unwrap();
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    };
    assert_eq!(read("a.b"), "c d");
    assert_eq!(read("gpg.format"), "ssh");
    assert_eq!(read("gpg.ssh.program"), signing.helper);
    assert_eq!(
        read("gpg.ssh.defaultKeyCommand"),
        format!("\"{}\" signing-key", signing.helper)
    );
    for (name, value) in signing.env(None) {
        // Whether commits are signed stays the person's own setting.
        assert!(!value.contains("gpgSign"));
        assert!(!name.contains("KEY"));
    }
}

/// A chat started from a signing chat's command inherits its settings. Kept
/// twice, the helper would find itself as the person's own program.
#[test]
fn settings_of_the_chat_that_started_this_one_are_replaced() {
    let at = |helper: &str| Signing {
        helper: helper.into(),
        state: "/s".into(),
        by: By::Device,
        every: false,
    };
    let first = at("/old/helper").env(Some("'a.b=c'".into()));
    let value = |env: &[(&str, String)], name: &str| {
        let found = env.iter().find(|(key, _)| *key == name);
        found.map(|(_, value)| value.clone())
    };
    let second = at("/new/helper").env(own(
        value(&first, "GIT_CONFIG_PARAMETERS"),
        value(&first, "SHEPRD_SIGNING_CONFIG"),
    ));
    let all = value(&second, "GIT_CONFIG_PARAMETERS").unwrap();
    let ours = value(&second, "SHEPRD_SIGNING_CONFIG").unwrap();
    assert!(!all.contains("/old/helper"), "{all}");
    assert_eq!(all.replace(&ours, "").trim(), "'a.b=c'");
}

/// The agents' own key needs no device, signs every commit where the person
/// never said whether to, and leaves their answer alone where they did.
#[cfg(unix)]
#[test]
fn the_agents_key_signs_unless_the_person_said() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("bin")).unwrap();
    std::fs::write(dir.path().join("bin").join(HELPER), "").unwrap();
    let keys = dir.path().join("remote/signing");
    record(&keys, true, true);
    let found = || signing(dir.path());
    let with = found().unwrap();
    assert_eq!(with.guide(Some("sheprd")), KEY_GUIDE);

    let every = |given: Option<&str>| {
        let env = with.clone().every_commit(dir.path(), given).env(None);
        env.iter()
            .any(|(_, value)| value.contains("commit.gpgSign=true"))
    };
    assert!(!every(Some("'commit.gpgSign=false'")));
    assert!(!every(Some("'commit.gpgSign=true'")));
    // The person's files may answer for a bare environment here.
    let answered = sheprd_client::new_command("git")
        .args(["config", "--get", "commit.gpgSign"])
        .current_dir(dir.path())
        .env_remove("GIT_CONFIG_PARAMETERS")
        .status()
        .unwrap()
        .success();
    assert_eq!(every(None), !answered);

    let file = keys.join(sheprd_client::commit_key::RECORD);
    let asks = std::fs::read_to_string(&file).unwrap();
    let asks = asks.replace("at_once", "ask");
    std::fs::write(&file, &asks).unwrap();
    assert_eq!(found().unwrap().guide(None), CONFIRM_GUIDE);

    // The phone signs, whatever key the record still names, and is to be
    // asked for every commit.
    std::fs::write(&file, asks.replace("\"ask\"", "\"phone\"")).unwrap();
    let phone = found().unwrap();
    assert_eq!(phone.guide(None), PHONE_GUIDE);
    assert_eq!(phone.every_commit(dir.path(), None).every, !answered);

    std::fs::write(&file, "not a record").unwrap();
    assert_eq!(found().unwrap().by, By::Phone, "it may say so");

    record(&keys, true, false);
    let without = found().unwrap();
    assert_eq!(without.guide(None), ELSEWHERE_GUIDE);
    assert!(
        without
            .guide(Some("/a/sheprd"))
            .contains("`/a/sheprd signing open`")
    );
    assert!(!without.every_commit(dir.path(), None).every);
    std::fs::write(keys.join("keys.json"), "{}").unwrap();
    assert_eq!(found().unwrap().guide(None), GUIDE);
    std::fs::remove_file(keys.join("keys.json")).unwrap();
    record(&keys, false, false);
    assert_eq!(found(), None);
}

/// With no key anywhere, the agent can offer one, but Git is left alone.
#[cfg(unix)]
#[test]
fn an_agent_without_a_key_is_told_how_to_make_one() {
    let dir = tempfile::tempdir().unwrap();
    let (beside, state) = (dir.path().join("bin"), dir.path().join("remote"));
    let sheprd = Path::new("/a/sheprd");
    let guide = |sheprd| guide_at(&beside, state.clone(), sheprd);
    assert_eq!(guide(Some(sheprd)), None, "nothing here could sign");
    std::fs::create_dir(&beside).unwrap();
    std::fs::write(beside.join(HELPER), "").unwrap();
    assert_eq!(guide(None), None, "no command to make it with");
    let offers = |text: Option<String>| text.unwrap().contains("`/a/sheprd signing create`");
    assert!(offers(guide(Some(sheprd))));
    assert_eq!(signing(dir.path()), None);

    // Also once the person removed the key, but not where one is only missing.
    record(&state.join("signing"), false, false);
    assert!(offers(guide(Some(sheprd))));
    record(&state.join("signing"), true, false);
    assert!(!offers(guide(Some(sheprd))));
}

/// What the daemon leaves of a key it knows, and keeps itself or not.
#[cfg(unix)]
fn record(keys: &Path, known: bool, kept: bool) {
    use sheprd_client::{commit_key::RECORD, link::ops, private_file};
    let public = "ssh-ed25519 AAAA agents".to_owned();
    let held = ops::CommitKeyHeld {
        updated_ms: 1,
        key: match (known, kept) {
            (false, _) => HeldKey::NONE,
            (true, false) => HeldKey::Known { public },
            (true, true) => HeldKey::Holds {
                public,
                protection: ops::Protection::Tpm,
            },
        },
        mode: Default::default(),
    };
    let file = keys.join(RECORD);
    private_file::prepare(&file).unwrap();
    std::fs::write(file, serde_json::to_vec(&held).unwrap()).unwrap();
}
