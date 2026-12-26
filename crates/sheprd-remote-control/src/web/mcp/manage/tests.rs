use super::*;

fn sample() -> Server {
    Server {
        name: "sample".into(),
        command: Some("fixture-command".into()),
        args: vec!["private-argument".into()],
        enabled: true,
        ..Default::default()
    }
}

#[test]
fn reductions_are_immediate_but_all_agents_requires_review() {
    let root = tempfile::tempdir().unwrap();
    let config = Config::at(root.path().join("config"));
    let record = gateway::Record::new(sample());
    config.edit(|s| s.put(None, record.clone())).unwrap();
    let revision = || {
        let s = config.read().unwrap();
        s.revision(s.find("sample").unwrap()).unwrap()
    };
    let original = revision();
    let update = |agents, revision| {
        execute(
            &config,
            "fixture".into(),
            Folders::new(),
            Request::Access {
                id: record.id,
                revision,
                agents,
                tools: Default::default(),
                policy: Policy::default(),
            },
        )
    };
    assert!(
        update(["codex".into()].into(), original.clone())
            .unwrap()
            .stage
            == Stage::Completed
    );
    assert!(matches!(
        update(Default::default(), original),
        Err(Error::Changed)
    ));
    let pending = update(Default::default(), revision()).unwrap();
    assert!(pending.stage == Stage::Pending);
    assert!(
        !config
            .read()
            .unwrap()
            .find("sample")
            .unwrap()
            .server
            .allows("claude")
    );
    assert!(review::status("fixture", pending.id.unwrap(), true).unwrap() == Stage::Cancelled);
    let result = execute(
        &config,
        "fixture".into(),
        Folders::new(),
        Request::Remove {
            id: record.id,
            revision: revision(),
        },
    )
    .unwrap();
    assert!(result.stage == Stage::Completed);
    assert!(config.read().unwrap().active().next().is_none());
}

#[cfg(unix)]
#[test]
fn disconnected_overview_contains_no_targets_or_arguments() {
    let root = tempfile::tempdir().unwrap();
    let config = Config::at(root.path().join("config"));
    config
        .edit(|s| s.put(None, gateway::Record::new(sample())))
        .unwrap();
    let data = snapshot(&config, Folders::new(), Default::default()).unwrap();
    assert!(!data.online);
    assert!(!data.features.contains(&"add"));
    let text = serde_json::to_string(&data).unwrap();
    assert!(!text.contains("fixture-command"));
    assert!(!text.contains("private-argument"));
}

#[test]
fn proposals_reject_secret_fields_and_unknown_folders() {
    assert!(
        serde_json::from_str::<Request>(r#"{"op":"import","ids":["a"],"token":"value"}"#).is_err()
    );
    let mut server = sample();
    server.args.push("--token".into());
    assert!(validate_draft(&server).is_err());
    server.args.clear();
    server.env.insert("VALUE".into(), "value".into());
    assert!(validate_draft(&server).is_err());
    let old = Policy::default();
    let mut proposed = old.clone();
    proposed.folders.insert("unknown".into(), false);
    assert!(check_policy(&proposed, &old, &Folders::new()).is_err());
    assert!(check_policy(&proposed, &proposed, &Folders::new()).is_ok());
}

/// One server for each new way to authenticate, as only the computer makes.
fn authenticated() -> Vec<Server> {
    let server = |name: &str, auth| Server {
        name: name.into(),
        url: Some("https://example.org/mcp".into()),
        auth,
        enabled: true,
        ..Default::default()
    };
    let mut keys = server("keys", Auth::Header);
    keys.header = Some("Authorization".into());
    keys.headers = vec!["DD-API-KEY".into()];
    keys.params = vec!["key".into()];
    let mut app = server("app", Auth::ClientCredentials);
    app.client_id = Some("client".into());
    app.app.client_auth = sheprd_mcp::client::ClientAuth::Basic;
    app.app.scope = Some("read".into());
    vec![keys, app]
}

#[test]
fn phone_changes_keep_fields_phones_do_not_know() {
    let root = tempfile::tempdir().unwrap();
    let config = Config::at(root.path().join("config"));
    for server in authenticated() {
        let record = gateway::Record::new(server.clone());
        config.edit(|s| s.put(None, record.clone())).unwrap();
        let act = |request: &dyn Fn(String) -> Request| {
            let s = config.read().unwrap();
            let revision = s.revision(s.find(&server.name).unwrap()).unwrap();
            let receipt = execute(&config, "keeps".into(), Folders::new(), request(revision));
            assert!(receipt.unwrap().stage == Stage::Completed);
            let s = config.read().unwrap();
            s.find(&server.name).unwrap().server.clone()
        };
        let next = act(&|revision| Request::Set {
            id: record.id,
            revision,
            enabled: false,
        });
        let mut expected = server.clone();
        expected.enabled = false;
        assert_eq!(next, expected);
        let next = act(&|revision| Request::Access {
            id: record.id,
            revision,
            agents: ["codex".into()].into(),
            tools: Default::default(),
            policy: Policy::default(),
        });
        expected.agents = ["codex".into()].into();
        assert_eq!(next, expected);
    }
}

#[test]
fn phones_read_how_a_server_authenticates_but_not_its_names() {
    let root = tempfile::tempdir().unwrap();
    let config = Config::at(root.path().join("config"));
    config
        .edit(|s| {
            s.allow_plaintext = true;
            for server in authenticated() {
                s.put(None, gateway::Record::new(server))?;
            }
            Ok(())
        })
        .unwrap();
    let data = snapshot(&config, Folders::new(), Default::default()).unwrap();
    let auth: Vec<_> = data.servers.iter().map(|r| r.auth).collect();
    assert_eq!(auth, ["header", "client_credentials"]);
    let text = serde_json::to_string(&data).unwrap();
    assert!(!text.contains("DD-API-KEY") && !text.contains("example.org"));
    // Nothing a phone may ask for signs these in with a browser.
    let s = config.read().unwrap();
    for r in s.active() {
        let login = Request::Review {
            id: r.id,
            revision: s.revision(r).unwrap(),
            action: ReviewAction::Login,
        };
        let answer = execute(&config, "login".into(), Folders::new(), login);
        assert!(matches!(answer, Err(Error::Invalid)));
    }
}

#[test]
fn drafts_from_phones_may_name_any_header() {
    let draft = |header: &str| {
        serde_json::from_value::<Server>(serde_json::json!({
            "name": "keys", "url": "https://example.org/mcp", "auth": "header",
            "header": header, "args": [], "secret_env": [], "workspace": false,
        }))
        .unwrap()
    };
    for header in ["X-Key", "Authorization", "DD-API-KEY"] {
        assert!(validate_draft(&draft(header)).is_ok(), "{header}");
    }
    assert!(validate_draft(&draft("Key: value")).is_err());
    let mut app = authenticated().remove(1);
    app.app.token_endpoint = Some("https://example.org/token?api_key=value".into());
    assert!(validate_draft(&app).is_err());
}

#[test]
fn a_phone_sign_in_says_when_the_computer_lacks_the_client_secret() {
    let root = tempfile::tempdir().unwrap();
    let config = Config::at(root.path().join("config"));
    let mut server = sample();
    server.command = None;
    server.args.clear();
    server.url = Some("https://example.org/mcp".into());
    server.auth = Auth::Oauth;
    server.client_id = Some("client".into());
    server.app.client_auth = sheprd_mcp::client::ClientAuth::Post;
    let record = gateway::Record::new(server);
    config
        .edit(|s| {
            s.allow_plaintext = true;
            s.put(None, record.clone())
        })
        .unwrap();
    let login = || {
        let s = config.read().unwrap();
        let revision = s.revision(s.find("sample").unwrap()).unwrap();
        let request = Request::Review {
            id: record.id,
            revision,
            action: ReviewAction::Login,
        };
        execute(&config, "secret".into(), Folders::new(), request)
    };
    assert!(matches!(login(), Err(Error::NeedsClientSecret)));
    config
        .save_client_secret(&record, "fixture-secret".to_owned().into())
        .unwrap();
    let pending = login().unwrap();
    assert!(pending.stage == Stage::Pending);
    assert!(review::status("secret", pending.id.unwrap(), true).unwrap() == Stage::Cancelled);
}
