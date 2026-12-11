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
    };
    let read = |name: &str| {
        let output = sheprd_client::new_command("git")
            .args(["config", "--get", name])
            .envs(signing.env(Some("'a.b=c d'".into()), None))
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
    for (name, value) in signing.env(None, None) {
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
    };
    let first = at("/old/helper").env(Some("'a.b=c'".into()), None);
    let value = |env: &[(&str, String)], name: &str| {
        let found = env.iter().find(|(key, _)| *key == name);
        found.map(|(_, value)| value.clone())
    };
    let second = at("/new/helper").env(
        value(&first, "GIT_CONFIG_PARAMETERS"),
        value(&first, "SHEPRD_SIGNING_CONFIG"),
    );
    let all = value(&second, "GIT_CONFIG_PARAMETERS").unwrap();
    let ours = value(&second, "SHEPRD_SIGNING_CONFIG").unwrap();
    assert!(!all.contains("/old/helper"), "{all}");
    assert_eq!(all.replace(&ours, "").trim(), "'a.b=c'");
}
