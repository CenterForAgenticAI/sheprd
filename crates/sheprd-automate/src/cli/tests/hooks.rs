//! `hooks`: list, show and forget the webhooks of `on_webhook` triggers.
use super::*;
use crate::store::{ScriptRow, Store};

#[test]
fn parses_hooks_commands() {
    assert_eq!(
        parse(args(&["hooks"])).unwrap(),
        Command::Hooks {
            action: crate::cli::hooks::Action::List,
            json: false,
        }
    );
    assert_eq!(
        parse(args(&[
            "hooks",
            "show",
            "ci.luau",
            "--trigger",
            "main-ci",
            "--json"
        ]))
        .unwrap(),
        Command::Hooks {
            action: crate::cli::hooks::Action::Show {
                script: "ci.luau".into(),
                trigger: "main-ci".into(),
            },
            json: true,
        }
    );
    assert!(parse(args(&["hooks", "forget", "ci.luau"])).is_err());
    assert!(parse(args(&["hooks", "show"])).is_err());
    assert!(parse(args(&["hooks", "rotate"])).is_err());
}

#[test]
fn lists_shows_and_forgets_a_hook() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::under(dir.path());
    fs::create_dir_all(&paths.state).unwrap();
    let file = dir.path().join("ci.luau");
    fs::write(&file, "-- a script").unwrap();
    let path = fs::canonicalize(&file)
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let store = Store::open(&paths.database()).unwrap();
    store
        .put_script(&ScriptRow {
            path: path.clone(),
            name: "ci".into(),
            seen_at: 1,
            ..ScriptRow::default()
        })
        .unwrap();
    let hook = store.hook(&path, "main-ci", 5).unwrap();

    let list = Command::Hooks {
        action: crate::cli::hooks::Action::List,
        json: false,
    };
    let (code, text) = output(&list, &paths);
    assert_eq!(code, ExitCode::SUCCESS);
    assert!(text.contains(&format!("/h/{}", hook.token)), "{text}");
    assert!(!text.contains(&hook.secret), "{text}");

    let show = Command::Hooks {
        action: crate::cli::hooks::Action::Show {
            script: file.clone(),
            trigger: "main-ci".into(),
        },
        json: true,
    };
    let (_, text) = output(&show, &paths);
    let value: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(value["secret"], hook.secret.as_str());
    assert_eq!(value["path"], format!("/h/{}", hook.token));
    assert_eq!(value["deliveries"], serde_json::json!([]));
    store
        .record_delivery(
            &path,
            "main-ci",
            &crate::store::hooks::DeliveryRow {
                delivery: "d1".into(),
                event: "workflow_run".into(),
                size: 12,
                received_at: 0,
                status: 202,
                outcome: "fired".into(),
            },
        )
        .unwrap();
    let text_show = Command::Hooks {
        action: crate::cli::hooks::Action::Show {
            script: file.clone(),
            trigger: "main-ci".into(),
        },
        json: false,
    };
    let (_, text) = output(&text_show, &paths);
    assert!(
        text.contains("1970-01-01T00:00:00Z  202 fired  workflow_run  12 bytes  d1"),
        "{text}"
    );

    let forget = Command::Hooks {
        action: crate::cli::hooks::Action::Forget {
            script: file.clone(),
            trigger: "main-ci".into(),
        },
        json: false,
    };
    assert_eq!(output(&forget, &paths).0, ExitCode::SUCCESS);
    assert!(store.hooks().unwrap().is_empty());
    let (code, text) = output(&show, &paths);
    assert_eq!(code, ExitCode::FAILURE);
    assert!(text.contains("no webhook for"), "{text}");
}

#[test]
fn parses_hooks_github_commands() {
    use crate::cli::hooks::{Action, github};
    let github_action = |list: &[&str]| match parse(args(list)).unwrap() {
        Command::Hooks {
            action: Action::Github(action),
            ..
        } => action,
        other => panic!("{other:?}"),
    };
    assert_eq!(
        github_action(&[
            "hooks",
            "github",
            "add",
            "ci.luau",
            "--trigger",
            "main-ci",
            "--yes"
        ]),
        github::Action::Add {
            script: "ci.luau".into(),
            trigger: "main-ci".into(),
            repo: None,
            yes: true,
        }
    );
    assert_eq!(
        github_action(&["hooks", "github", "remove", "--repo", "o/r", "42"]),
        github::Action::RemoveId {
            repo: "o/r".into(),
            id: 42,
            yes: false,
        }
    );
    assert_eq!(
        github_action(&["hooks", "github", "list", "--repo", "o/r"]),
        github::Action::List { repo: "o/r".into() }
    );
    for bad in [
        &["hooks", "github"][..],
        &["hooks", "github", "add", "--trigger", "x"],
        &["hooks", "github", "add", "ci.luau"],
        &["hooks", "github", "list"],
        &["hooks", "github", "remove", "--repo", "o/r", "nope"],
    ] {
        assert!(parse(args(bad)).is_err(), "{bad:?}");
    }
}

/// A `gh` that logs its arguments and stdin, and answers a repository's
/// webhook list.
#[cfg(unix)]
fn fake_gh(dir: &Path, hooks: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let log = dir.join("gh.log");
    let list = dir.join("hooks.json");
    fs::write(&list, hooks).unwrap();
    let script = dir.join("gh");
    fs::write(
        &script,
        format!(
            "#!/bin/sh\necho \"$*\" >> '{log}'\ncase \"$*\" in\n  *--input*) cat >> '{log}' ;;\nesac\ncase \"$*\" in\n  *'GET repos/o/r/hooks'*) cat '{list}' ;;\n  *'POST repos/o/r/hooks'*) echo '{{\"id\": 77}}' ;;\nesac\n",
            log = log.display(),
            list = list.display()
        ),
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    script
}

#[cfg(unix)]
#[test]
fn github_list_tells_webhooks_apart_and_remove_touches_only_sheprds() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::under(dir.path());
    fs::create_dir_all(&paths.state).unwrap();
    let token = "u".repeat(43);
    let gh = fake_gh(
        dir.path(),
        &format!(
            r#"[{{"id": 5, "active": true, "events": ["push"], "config": {{"url": "https://x.zone.test/h/{token}"}}}},
               {{"id": 6, "active": true, "events": ["push"], "config": {{"url": "https://ci.example.com/hook?key=s3cret"}}}}]"#
        ),
    );
    fs::create_dir_all(paths.settings().parent().unwrap()).unwrap();
    fs::write(paths.settings(), format!("gh = \"{}\"\n", gh.display())).unwrap();
    Store::open(&paths.database()).unwrap();
    let list = Command::Hooks {
        action: crate::cli::hooks::Action::Github(crate::cli::hooks::github::Action::List {
            repo: "o/r".into(),
        }),
        json: false,
    };
    let (code, text) = output(&list, &paths);
    assert_eq!(code, ExitCode::SUCCESS, "{text}");
    assert!(text.contains("5  Sheprd, another computer"), "{text}");
    assert!(text.contains("6  not Sheprd's  ci.example.com"), "{text}");
    assert!(!text.contains("s3cret"), "{text}");

    let remove = |id, yes| Command::Hooks {
        action: crate::cli::hooks::Action::Github(crate::cli::hooks::github::Action::RemoveId {
            repo: "o/r".into(),
            id,
            yes,
        }),
        json: false,
    };
    let (_, text) = output(&remove(5, false), &paths);
    assert!(text.contains("Nothing deleted"), "{text}");
    let log = fs::read_to_string(dir.path().join("gh.log")).unwrap();
    assert!(!log.contains("DELETE"), "{log}");
    let (code, text) = output(&remove(6, true), &paths);
    assert_eq!(code, ExitCode::FAILURE);
    assert!(text.contains("not a Sheprd webhook"), "{text}");
    let (code, text) = output(&remove(5, true), &paths);
    assert_eq!(code, ExitCode::SUCCESS, "{text}");
    let log = fs::read_to_string(dir.path().join("gh.log")).unwrap();
    assert!(
        log.contains("api --method DELETE repos/o/r/hooks/5"),
        "{log}"
    );
    assert!(!log.contains("hooks/6"), "{log}");
}

#[cfg(unix)]
#[test]
fn github_add_says_what_it_would_make_then_makes_it_with_the_secret_on_stdin() {
    use crate::cli::hooks::github::{Adding, add};
    use sheprd_core_client::agent::Until;
    let dir = tempfile::tempdir().unwrap();
    let gh = fake_gh(dir.path(), "[]");
    let store = Store::open(&dir.path().join("state.db")).unwrap();
    let hook = store.hook("/s/ci.luau", "main-ci", 1).unwrap();
    let stop = std::sync::atomic::AtomicBool::new(false);
    let until = || Until {
        deadline: std::time::Instant::now() + std::time::Duration::from_secs(10),
        stop: &stop,
    };
    let url = format!("https://abc.zone.test/h/{}", hook.token);
    let events = ["workflow_run".to_owned()];
    let adding = |yes| Adding {
        path: "/s/ci.luau",
        trigger: "main-ci",
        secret: &hook.secret,
        slug: "o/r",
        events: &events,
        url: &url,
        yes,
    };
    let (text, _) = add(&store, Some(&gh), &adding(false), &until).unwrap();
    assert!(text.contains("Nothing created"), "{text}");
    assert!(text.contains("workflow_run"), "{text}");
    assert!(!text.contains(&hook.secret), "{text}");
    assert_eq!(store.hooks().unwrap()[0].github, None);

    let (text, value) = add(&store, Some(&gh), &adding(true), &until).unwrap();
    assert_eq!(value["id"], 77, "{text}");
    assert_eq!(
        store.hooks().unwrap()[0].github,
        Some(("o/r".to_owned(), 77))
    );
    let log = fs::read_to_string(dir.path().join("gh.log")).unwrap();
    let call = log.lines().find(|line| line.contains("POST")).unwrap();
    // The secret travels on stdin, never in the arguments.
    assert_eq!(call, "api --method POST repos/o/r/hooks --input -");
    assert!(
        log.contains(&format!("\"secret\":\"{}\"", hook.secret)),
        "{log}"
    );
    assert_eq!(log.matches(&hook.secret).count(), 1, "{log}");
}
