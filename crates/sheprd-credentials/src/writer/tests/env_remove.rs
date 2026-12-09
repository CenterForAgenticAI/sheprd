//! Removing a key from an env file, and the computer-scope `env` file.
use super::*;

#[test]
fn removing_a_key_keeps_the_other_lines() {
    let workspace = tempfile::tempdir().unwrap();
    let creds = tempfile::tempdir().unwrap();
    let roots = roots(workspace.path(), creds.path(), None);
    let path = workspace.path().join(".env.local");
    std::fs::write(&path, "# mine\nOTHER=1\nKEY=old\n").unwrap();
    let dest = parse_destination("env-file:.env.local").unwrap();

    write(&roots, "KEY", &dest, &secret()).unwrap();
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        format!("# mine\nOTHER=1\nKEY={SECRET}\n")
    );
    assert!(remove(&roots, "KEY", &dest).unwrap());
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "# mine\nOTHER=1\n"
    );
    // Nothing left to remove, and a key that only shares a prefix stays.
    assert!(!remove(&roots, "KEY", &dest).unwrap());
    assert!(!remove(&roots, "OTHE", &dest).unwrap());
    #[cfg(unix)]
    assert_eq!(mode(&path), 0o600);
}

#[test]
fn removing_the_last_key_deletes_the_file() {
    let workspace = tempfile::tempdir().unwrap();
    let creds = tempfile::tempdir().unwrap();
    let roots = roots(workspace.path(), creds.path(), None);
    let dest = parse_destination("env-file:nested/.env").unwrap();
    write(&roots, "KEY", &dest, &secret()).unwrap();
    assert!(workspace.path().join("nested/.env").is_file());
    assert!(remove(&roots, "KEY", &dest).unwrap());
    assert!(!workspace.path().join("nested/.env").exists());
    // A missing file has nothing to remove.
    assert!(!remove(&roots, "KEY", &dest).unwrap());
}

#[test]
fn multiline_values_stay_on_one_quoted_line() {
    let workspace = tempfile::tempdir().unwrap();
    let creds = tempfile::tempdir().unwrap();
    let roots = roots(workspace.path(), creds.path(), None);
    let dest = parse_destination("env-file:.env").unwrap();
    let value = SecretValue::new("a b\n\"c\"$".to_owned()).unwrap();
    write(&roots, "KEY", &dest, &value).unwrap();
    assert_eq!(
        std::fs::read_to_string(workspace.path().join(".env")).unwrap(),
        "KEY=\"a b\\n\\\"c\\\"$\"\n"
    );
}

#[test]
fn computer_scope_env_lives_in_its_own_private_file() {
    let workspace = tempfile::tempdir().unwrap();
    let state = tempfile::tempdir().unwrap();
    let env = state.path().join("vault").join("env");
    let roots = Roots {
        workspace: None,
        ..roots(workspace.path(), state.path(), Some(&env))
    };
    let receipt = write(&roots, "OPENAI_API_KEY", &Destination::Env, &secret()).unwrap();
    assert_eq!(
        receipt.summary,
        "Saved OPENAI_API_KEY (24 bytes) for agents started on this computer"
    );
    assert_eq!(
        std::fs::read_to_string(&env).unwrap(),
        format!("OPENAI_API_KEY={SECRET}\n")
    );
    #[cfg(unix)]
    {
        assert_eq!(mode(&env), 0o600);
        assert_eq!(mode(env.parent().unwrap()), 0o700);
    }
    assert!(remove(&roots, "OPENAI_API_KEY", &Destination::Env).unwrap());
    assert!(!env.exists());
    // Without an env file, as on the desktop card, `env` is refused.
    let none = Roots { env: None, ..roots };
    assert!(matches!(
        write(&none, "OPENAI_API_KEY", &Destination::Env, &secret()),
        Err(Error::InvalidDestination)
    ));
}
