//! `hooks github connect|disconnect|status`: a repository's own webhook.
use super::*;
use crate::cli::hooks::{Action, repository};
#[cfg(unix)]
use crate::{
    cli::hooks::repository::{connect, disconnect, status},
    store::{Store, hooks::DeliveryRow},
};

#[test]
fn parses_the_repository_commands() {
    let action = |list: &[&str]| {
        parse(args(list)).map(|command| match command {
            Command::Hooks {
                action: Action::Repository(action),
                ..
            } => action,
            other => panic!("{other:?}"),
        })
    };
    let repo = || "o/r".to_owned();
    let base = ["hooks", "github"];
    let with = |rest: &[&str]| action(&[&base, rest].concat());
    assert_eq!(
        with(&["connect", "--repo", "o/r", "--yes"]).unwrap(),
        repository::Action::Connect {
            repo: repo(),
            yes: true
        }
    );
    assert_eq!(
        with(&["disconnect", "--repo", "o/r"]).unwrap(),
        repository::Action::Disconnect {
            repo: repo(),
            yes: false
        }
    );
    assert_eq!(
        with(&["status", "--json"]).unwrap(),
        repository::Action::Status { repo: None }
    );
    for bad in [
        &["connect"][..],
        &["connect", "x.luau", "--repo", "o/r"],
        &["connect", "--repo", "o/r", "--trigger", "x"],
        &["status", "--yes"],
    ] {
        assert!(with(bad).is_err(), "{bad:?}");
    }
}

/// A `gh` that logs its arguments, has no webhooks, and makes number 77.
#[cfg(unix)]
fn fake_gh(dir: &Path) -> PathBuf {
    let gh = dir.join("gh");
    crate::testing::write_executable(
        &gh,
        &format!(
            "#!/bin/sh\necho \"$*\" >> '{}'\ncase \"$*\" in\n  *--input*) cat > /dev/null ;;\nesac\ncase \"$*\" in\n  *'GET repos/'*) echo '[]' ;;\n  *POST*) echo '{{\"id\": 77}}' ;;\nesac\n",
            dir.join("gh.log").display()
        ),
    );
    gh
}

#[cfg(unix)]
#[test]
fn a_repository_connects_only_with_yes_and_says_when_github_last_sent() {
    let dir = tempfile::tempdir().unwrap();
    let gh = fake_gh(dir.path());
    let store = Store::open(&dir.path().join("state.db")).unwrap();
    let calls = || fs::read_to_string(dir.path().join("gh.log")).unwrap_or_default();
    let base = || Ok("https://abc.zone.test/h/".to_owned());
    let none = crate::hooks::address::Unready::Off;
    assert!(connect(&store, Some(&gh), "O/R", Err(none), true).is_err());
    assert!(connect(&store, Some(&gh), "nonsense", base(), true).is_err());

    let (text, _) = connect(&store, Some(&gh), "O/R", base(), false).unwrap();
    assert!(text.contains("Nothing created"), "{text}");
    assert!(!calls().contains("POST"), "{}", calls());
    let (_, json) = status(&store, None).unwrap();
    assert_eq!(json["repositories"], serde_json::json!([]));

    let (text, json) = connect(&store, Some(&gh), "O/R", base(), true).unwrap();
    assert_eq!(json["id"], 77, "{text}");
    let row = store.hooks().unwrap().remove(0);
    assert!(!text.contains(&row.secret), "{text}");
    assert_eq!(row.repository(), Some("o/r"));
    let (_, json) = status(&store, Some("O/R")).unwrap();
    assert_eq!(json["repositories"][0]["state"], "waiting");
    // A repository automations run on, but without a webhook of its own.
    let checkout = dir.path().join("other");
    for args in [
        &["init", "-q", checkout.to_str().unwrap()][..],
        &[
            "-C",
            checkout.to_str().unwrap(),
            "remote",
            "add",
            "origin",
            "https://github.com/O/Other.git",
        ],
    ] {
        assert!(
            sheprd_client::new_command("git")
                .args(args)
                .status()
                .unwrap()
                .success()
        );
    }
    store.add_repo(checkout.to_str().unwrap(), 1).unwrap();
    let (text, json) = status(&store, None).unwrap();
    assert_eq!(json["not_connected"], serde_json::json!(["o/other"]));
    assert!(text.contains("Not connected yet: o/other"), "{text}");
    // What makes the app start a daemon for it, without any script.
    let paths = Paths::under(dir.path());
    let report = crate::report::status(&paths, &store, &Default::default(), 0).unwrap();
    assert_eq!(report.connected, ["o/r"]);
    let delivery = |status, event: &str, at| DeliveryRow {
        about: Default::default(),
        delivery: "d".into(),
        event: event.into(),
        size: 2,
        received_at: at,
        status,
        outcome: "ping".into(),
    };
    for row_ in [delivery(200, "ping", 60), delivery(401, "push", 90)] {
        store.record_delivery(&row.path, &row.name, &row_).unwrap();
    }
    let (text, json) = status(&store, None).unwrap();
    assert_eq!(
        json["repositories"][0],
        serde_json::json!({ "repo": "o/r", "state": "connected", "id": 77,
            "last_delivery_at": 60, "last_event": "ping" })
    );
    assert!(text.contains("1970-01-01T00:01:00Z (ping)"), "{text}");
    let (_, json) = status(&store, Some("o/other")).unwrap();
    assert_eq!(json["repositories"], serde_json::json!([]));

    let (text, _) = disconnect(&store, Some(&gh), "o/r", false).unwrap();
    assert!(text.contains("Nothing deleted"), "{text}");
    assert!(!calls().contains("DELETE"), "{}", calls());
    disconnect(&store, Some(&gh), "o/r", true).unwrap();
    assert!(calls().contains("api --method DELETE repos/o/r/hooks/77"));
    assert!(store.hooks().unwrap().is_empty());
    assert!(disconnect(&store, Some(&gh), "o/r", true).is_err());
}

#[test]
fn a_command_that_makes_github_send_here_starts_the_daemon() {
    let command = |rest: &[&str]| parse(args(&[&["hooks", "github"], rest].concat())).unwrap();
    for sends in [
        &["connect", "--repo", "o/r", "--yes"][..],
        &["add", "ci.luau", "--trigger", "ci", "--yes"],
    ] {
        assert!(run::receives_webhooks(&command(sends)), "{sends:?}");
    }
    for quiet in [
        &["connect", "--repo", "o/r"][..],
        &["add", "ci.luau", "--trigger", "ci"],
        &["disconnect", "--repo", "o/r", "--yes"],
        &["status"],
    ] {
        assert!(!run::receives_webhooks(&command(quiet)), "{quiet:?}");
    }
}

#[test]
fn commands_that_change_webhooks_take_turns() {
    use crate::cli::hooks::{changes, turn::Turn};
    use std::time::{Duration, Instant};

    let changes = |rest: &[&str]| match parse(args(&[&["hooks"], rest].concat())).unwrap() {
        Command::Hooks { action, .. } => changes(&action),
        other => panic!("{other:?}"),
    };
    let target = ["ci.luau", "--trigger", "ci"];
    for writes in [
        &["rotate"][..],
        &["forget"],
        &["github", "add", "--yes"],
        &["github", "remove", "--yes"],
    ] {
        assert!(changes(&[writes, &target].concat()), "{writes:?}");
    }
    assert!(changes(&["github", "connect", "--repo", "o/r", "--yes"]));
    assert!(changes(&["github", "disconnect", "--repo", "o/r", "--yes"]));
    assert!(changes(&[
        "github", "remove", "--repo", "o/r", "7", "--yes"
    ]));
    for reads in [&["show"][..], &["github", "add"], &["github", "remove"]] {
        assert!(!changes(&[reads, &target].concat()), "{reads:?}");
    }
    assert!(!changes(&["github", "status"]));

    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::under(dir.path());
    let first = Turn::take(&paths, Duration::ZERO).unwrap();
    let error = Turn::take(&paths, Duration::ZERO).err().unwrap();
    assert!(error.to_string().contains("nothing changed"), "{error}");

    // A real command waits for its turn before it reads the hook.
    let forget = parse(args(&["hooks", "forget", "gone.luau", "--trigger", "ci"])).unwrap();
    let started = Instant::now();
    let held = Duration::from_millis(200);
    std::thread::scope(|scope| {
        let second = scope.spawn(|| {
            let _ = output(&forget, &paths);
            started.elapsed()
        });
        std::thread::sleep(held);
        drop(first);
        assert!(second.join().unwrap() >= held);
    });
}
