use super::*;

#[test]
fn the_github_cli_is_read_outside_the_credential_lock() {
    let profile = restore(Store::Environment, &Account::Main, true, || {
        // Another window's credential work must not wait on `gh`.
        let (tx, rx) = mpsc::sync_channel(1);
        thread::spawn(move || {
            let _ = tx.send(transaction(|| Ok(())).is_ok());
        });
        assert!(rx.recv_timeout(Duration::from_secs(5)).unwrap());
        Ok(Profile {
            server: Server::GitHub,
            login: "cli-user".into(),
            avatar_url: String::new(),
            token: std::sync::Arc::new("gho_fixture".into()),
            source: crate::Source::GitHubCli { repo_scope: true },
            organizations: None,
            access: Default::default(),
        })
    })
    .unwrap()
    .unwrap();
    assert!(profile.source.github_cli());
}

#[test]
fn only_the_main_and_device_accounts_read_a_github_cli() {
    let host = Account::host("0123456789abcdef0123456789abcdef").unwrap();
    // A device's marker is read with the reader `load_profile` names: the
    // device's own GitHub CLI.
    let profile = restore(Store::Environment, &host, true, || {
        Ok(Profile {
            server: Server::GitHub,
            login: "device-user".into(),
            avatar_url: String::new(),
            token: std::sync::Arc::new("gho_device".into()),
            source: crate::Source::GitHubCli { repo_scope: true },
            organizations: None,
            access: Default::default(),
        })
    })
    .unwrap()
    .unwrap();
    assert_eq!(profile.login, "device-user");
    // Before the device's target is known, a host's session choice reads
    // nothing, never this computer's `gh`.
    assert!(
        load_profile(Store::Environment, &host, true, None)
            .unwrap()
            .is_none()
    );
    // An additional account has no GitHub CLI of its own, wherever it is.
    let additional = Account::additional("0123456789abcdef0123456789abcdef").unwrap();
    assert!(
        load_profile(Store::Environment, &additional, true, Some("studio"))
            .unwrap()
            .is_none()
    );
    // Without the choice there is no store to hold a marker, so no `gh` either.
    assert!(
        restore(Store::Environment, &Account::Main, false, || panic!(
            "must not read gh"
        ))
        .unwrap()
        .is_none()
    );
    assert!(
        load_profile(Store::Environment, &host, false, Some("studio"))
            .unwrap()
            .is_none()
    );
}
