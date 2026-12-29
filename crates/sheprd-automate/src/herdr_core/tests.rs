use super::*;
use crate::testing::Fixture;
use sheprd_chat_protocol::PiProgram;

#[test]
fn a_known_harness_starts_its_own_program_and_another_runs_as_named() {
    for (harness, program) in [
        ("claude", "claude"),
        ("opencode", "opencode"),
        ("my-agent", "my-agent"),
    ] {
        let argv = argv(harness, || panic!("only the pi agent reads the settings"));
        assert_eq!(argv.unwrap(), [program]);
    }
}

#[test]
fn a_pi_harness_runs_the_hosts_chosen_build() {
    let pi = |choice| argv("pi", || Ok(choice)).unwrap();
    assert_eq!(pi(Some(PiProgram::PiBolt)), ["pi-bolt"]);
    assert_eq!(pi(Some(PiProgram::Pig)), ["pig"]);
    assert_eq!(pi(None), ["pi"]);
}

#[test]
fn a_pi_harness_reports_settings_that_cannot_be_read() {
    let result = argv("pi", || {
        Err(SettingsError::Read {
            path: "/sheprd/config-gpui.toml".into(),
            source: std::io::Error::other("denied"),
        })
    });
    assert!(matches!(result, Err(Error::Settings(_))));
}

#[test]
fn a_worktree_lands_where_herdr_would_put_it_from_the_base() {
    let fixture = Fixture::new();
    let repo = fixture.repo();
    let root = fixture.root().join("worktrees");
    let checkout = worktree::add(&repo, "automate/nightly-1-2", "main", &root, || false).unwrap();
    assert_eq!(checkout, root.join("repo").join("automate-nightly-1-2"));
    assert!(checkout.join("README.md").is_file());
}

#[test]
fn a_chat_is_told_apart_by_its_labels_and_sends_no_name() {
    let endpoint = sheprd_chat_protocol::EndpointId::random();
    let argv = ["sheprd-acp".to_owned(), "claude".to_owned()];
    let run = chat_run(&argv, "/checkout", "nightly-1", Some("s1"), &endpoint);
    assert_eq!(run.name, None);
    assert_eq!(run.labels[RUN_LABEL], "nightly-1");
    assert_eq!(run.labels[SPACE_LABEL], "s1");
    assert_eq!(run.labels[sheprd_chat_protocol::TOKEN], endpoint.as_str());
}
