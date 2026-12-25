use super::*;
use control::{ControlCommand, McpClient, McpCommand};

fn mcp(args: &[&str]) -> Result<ControlCommand, CliError> {
    let mut all = vec!["mcp"];
    all.extend_from_slice(args);
    match LaunchOptions::parse(all)?.mode {
        LaunchMode::Control(invocation) => Ok(invocation.command),
        mode => panic!("{mode:?}"),
    }
}

#[test]
fn mcp_serves_by_default_and_prints_one_or_every_clients_setup() {
    assert_eq!(mcp(&[]).unwrap(), ControlCommand::Mcp(McpCommand::Serve));
    assert_eq!(
        mcp(&["serve"]).unwrap(),
        ControlCommand::Mcp(McpCommand::Serve)
    );
    assert_eq!(
        mcp(&["config"]).unwrap(),
        ControlCommand::Mcp(McpCommand::Config { client: None })
    );
    for client in McpClient::ALL {
        assert_eq!(
            mcp(&["config", "--client", client.key()]).unwrap(),
            ControlCommand::Mcp(McpCommand::Config {
                client: Some(*client)
            })
        );
    }
}

#[test]
fn mcp_refuses_unknown_verbs_clients_and_leftovers() {
    assert!(mcp(&["start"]).is_err());
    assert!(mcp(&["config", "--client", "vscode"]).is_err());
    assert!(mcp(&["serve", "extra"]).is_err());
}

#[test]
fn gateway_changes_open_a_review_and_never_take_secrets() {
    use crate::control::protocol::app::McpAction;
    assert_eq!(
        mcp(&["servers", "list"]).unwrap(),
        ControlCommand::Mcp(McpCommand::Servers(None))
    );
    assert!(
        matches!(mcp(&["servers","add","sample","tool","--","--stdio"]),Ok(ControlCommand::Mcp(McpCommand::Review{action:McpAction::Add{args,..},..})) if args==["--stdio"])
    );
    assert!(mcp(&["servers", "sign-in", "sample", "--token", "no"]).is_err());
    assert!(mcp(&["servers", "enable", "bad/name"]).is_err());
    for flag in ["--client-secret", "--secret", "--token", "--value"] {
        assert!(mcp(&["servers", "add", "a", "https://a.example/mcp", flag, "no"]).is_err());
    }
    assert_eq!(
        mcp(&["servers", "status", "sample"]).unwrap(),
        ControlCommand::Mcp(McpCommand::Servers(Some("sample".into())))
    );
}

#[test]
fn a_new_server_names_how_it_signs_in() {
    use crate::control::protocol::app::{McpAction, McpAuth, McpSignIn};
    const URL: &str = "https://a.example/mcp?project_ref=x";
    let add = |options: &[&str]| {
        let mut args = vec!["servers", "add", "a", URL];
        args.extend_from_slice(options);
        match mcp(&args)? {
            ControlCommand::Mcp(McpCommand::Review {
                action: McpAction::Add {
                    target, sign_in, ..
                },
                ..
            }) => {
                assert_eq!(target, URL);
                Ok::<McpSignIn, CliError>(*sign_in)
            }
            other => panic!("{other:?}"),
        }
    };
    assert!(add(&[]).unwrap().is_empty());
    for (name, auth) in [
        ("oauth", McpAuth::Oauth),
        ("bearer", McpAuth::Bearer),
        ("keys", McpAuth::Keys),
        ("client-credentials", McpAuth::ClientCredentials),
        ("none", McpAuth::None),
    ] {
        assert_eq!(add(&["--auth", name]).unwrap().auth, Some(auth));
    }
    let keys = add(&["--header", "X-A", "--param", "api_key", "--header", "X-B"]).unwrap();
    assert_eq!(keys.auth, Some(McpAuth::Keys));
    assert_eq!(keys.headers, ["X-A", "X-B"]);
    assert_eq!(keys.params, ["api_key"]);
    let app = add(&[
        "--client-id",
        "app",
        "--scope",
        "read write",
        "--callback-url",
        "http://localhost:9000/cb",
    ])
    .unwrap();
    assert_eq!(app.client_id.as_deref(), Some("app"));
    assert_eq!(app.scope.as_deref(), Some("read write"));
    assert_eq!(
        app.callback_url.as_deref(),
        Some("http://localhost:9000/cb")
    );
    for wrong in [
        &["--auth", "magic"][..],
        &["--auth", "bearer", "--header", "X-A"],
        &["--auth", "bearer", "--client-id", "app"],
        &[
            "--auth",
            "client-credentials",
            "--callback-url",
            "http://localhost:1/",
        ],
        // A value, not only a name.
        &["--header", "X-A: secret"],
        &["--param", "api_key=secret"],
    ] {
        assert!(add(wrong).is_err(), "{wrong:?}");
    }
    let secret = mcp(&["servers", "add", "a", "https://a.example/mcp?token=hunter2"]);
    assert!(!secret.unwrap_err().to_string().contains("hunter2"));
    assert!(mcp(&["servers", "add", "a", "/bin/tool", "--auth", "bearer"]).is_err());
}
