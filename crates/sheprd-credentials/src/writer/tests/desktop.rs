//! The desktop card's writes, moved here from `sheprd-gpui` with the writer.
use super::*;

#[test]
fn vault_injects_0600_env_file_uses_private_credentials_store_and_redacts_debug() {
    let secret = secret();
    assert!(!format!("{secret:?}").contains(SECRET));
    assert!(parse_destination("env-file:../escape.env").is_err());
    assert!(parse_destination("env-file:/etc/passwd").is_err());
    assert!(parse_destination(r"env-file:\Windows\win.ini").is_err());
    assert!(parse_destination("env-file:.").is_err());
    assert!(validate_key("BAD KEY").is_err());

    let workspace = tempfile::tempdir().unwrap();
    let creds = tempfile::tempdir().unwrap();
    let dest = parse_destination("env-file:.env.test.local").unwrap();

    // Missing workspace root must fail rather than falling back to temp dir.
    let no_workspace = Roots {
        workspace: None,
        ..roots(workspace.path(), creds.path(), None)
    };
    assert!(matches!(
        write(&no_workspace, "STRIPE_TEST_KEY", &dest, &secret),
        Err(Error::WorkspaceNotFound)
    ));

    let roots = roots(workspace.path(), creds.path(), None);
    let receipt = write(&roots, "STRIPE_TEST_KEY", &dest, &secret).unwrap();
    assert!(!receipt.summary.contains(SECRET));
    assert_eq!(
        receipt.summary,
        "Injected STRIPE_TEST_KEY (24 bytes) into .env.test.local (mode 0600; redacted from chat)"
    );

    let written = std::fs::read_to_string(workspace.path().join(".env.test.local")).unwrap();
    assert_eq!(written, format!("STRIPE_TEST_KEY={SECRET}\n"));

    #[cfg(unix)]
    {
        assert_eq!(mode(&workspace.path().join(".env.test.local")), 0o600);

        // Keychain destination must store in credentials_dir (outside workspace),
        // never in a `.sheprd-vault` directory inside the project repo.
        let kc_dest = parse_destination("keychain:stripe-dev").unwrap();
        let kc_receipt = write(&roots, "STRIPE_TEST_KEY", &kc_dest, &secret).unwrap();
        assert!(!kc_receipt.summary.contains(SECRET));
        assert!(!workspace.path().join(".sheprd-vault").exists());
        let saved_path = creds.path().join("agent-stripe-dev-STRIPE_TEST_KEY");
        assert!(saved_path.exists());
        assert_eq!(mode(&saved_path), 0o600);

        // Removing it deletes the saved record.
        assert!(remove(&roots, "STRIPE_TEST_KEY", &kc_dest).unwrap());
        assert!(!saved_path.exists());

        // Refuse symlink target.
        let link = workspace.path().join(".env.link");
        std::os::unix::fs::symlink(workspace.path().join(".env.test.local"), &link).unwrap();
        let link_dest = parse_destination("env-file:.env.link").unwrap();
        assert!(matches!(
            write(&roots, "STRIPE_TEST_KEY", &link_dest, &secret),
            Err(Error::SymlinkRefused { .. })
        ));
    }
}

#[test]
fn values_are_bounded_and_non_blank() {
    assert!(matches!(
        SecretValue::new("  \n".to_owned()),
        Err(Error::EmptySecret)
    ));
    assert!(matches!(
        SecretValue::new("x".repeat(crate::LIMIT + 1)),
        Err(Error::SecretTooLarge { .. })
    ));
    assert!(SecretValue::new("x".repeat(crate::LIMIT)).is_ok());
    assert!(validate_key(&"K".repeat(MAX_KEY)).is_ok());
    assert!(validate_key(&"K".repeat(MAX_KEY + 1)).is_err());
    assert!(validate_key("9LIVES").is_err());
    assert!(validate_key("_OK_1").is_ok());
}

#[test]
fn destinations_parse_to_their_canonical_form() {
    for raw in [
        "env-file:.env.local",
        "env-file:config/.env",
        "file:.secrets/deploy_key",
        "keychain:stripe-dev",
        "env",
    ] {
        assert_eq!(parse_destination(raw).unwrap().to_string(), raw);
    }
    assert_eq!(
        parse_destination(" env-file:./a/./b ").unwrap().to_string(),
        "env-file:a/b"
    );
    for escape in ["file:../x", "file:/etc/x", "file:a/../../x", r"file:\x"] {
        assert!(
            matches!(parse_destination(escape), Err(Error::PathEscapesRoot)),
            "{escape}"
        );
    }
    for invalid in [
        "",
        "envs",
        "file:",
        "keychain:",
        "keychain:a b",
        "dotenv:.env",
        "file:.",
    ] {
        assert!(
            matches!(parse_destination(invalid), Err(Error::InvalidDestination)),
            "{invalid}"
        );
    }
    assert!(parse_destination(&format!("file:{}", "a".repeat(MAX_DESTINATION))).is_err());
}
