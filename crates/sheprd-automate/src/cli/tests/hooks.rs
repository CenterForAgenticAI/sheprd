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
    assert!(parse(args(&["hooks", "list", "--secret"])).is_err());
    assert_eq!(
        parse(args(&[
            "hooks",
            "rotate",
            "ci.luau",
            "--trigger",
            "main-ci",
            "--secret"
        ]))
        .unwrap(),
        Command::Hooks {
            action: crate::cli::hooks::Action::Rotate {
                script: "ci.luau".into(),
                trigger: "main-ci".into(),
                secret: true,
            },
            json: false,
        }
    );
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
                about: Default::default(),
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
            r#"[{{"id": 5, "active": true, "events": ["push"], "config": {{"url": "https://abcdefghij.aaaabbbbccccdddd.zone.test/h/{token}"}}}},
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
    assert!(text.contains("5  unknown computer"), "{text}");
    assert!(text.contains("6  not Sheprd's  ci.example.com"), "{text}");
    assert!(!text.contains("s3cret") && !text.contains(&token), "{text}");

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

#[cfg(unix)]
#[test]
fn github_add_changes_a_repository_only_for_the_approved_script() {
    use sheprd_automation::Source;
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::under(dir.path());
    fs::create_dir_all(&paths.state).unwrap();
    let gh = fake_gh(dir.path(), "[]");
    fs::create_dir_all(paths.settings().parent().unwrap()).unwrap();
    fs::write(paths.settings(), format!("gh = \"{}\"\n", gh.display())).unwrap();
    let file = dir.path().join("ci.luau");
    let write = |repo: &str| {
        let source = format!(
            r#"sheprd.on_webhook({{ name = "main-ci", github = {{ repo = "{repo}" }} }}, function(fire)
  notify("ci")
end)
"#
        );
        fs::write(&file, source).unwrap();
        Source::read(&file).unwrap().hash
    };
    let approved = write("o/r");
    let path = fs::canonicalize(&file).unwrap();
    let path = path.to_string_lossy();
    let store = Store::open(&paths.database()).unwrap();
    store
        .put_script(&ScriptRow {
            path: path.to_string(),
            name: "ci".into(),
            seen_at: 1,
            ..ScriptRow::default()
        })
        .unwrap();
    store.hook(&path, "main-ci", 1).unwrap();
    store.approve(&path, &approved, "test", 1).unwrap();
    // Pulled since: another repository, which nobody approved.
    write("else/where");
    let add = Command::Hooks {
        action: crate::cli::hooks::Action::Github(crate::cli::hooks::github::Action::Add {
            script: file.clone(),
            trigger: "main-ci".into(),
            repo: None,
            yes: true,
        }),
        json: false,
    };
    let (code, text) = output(&add, &paths);
    assert_eq!(code, ExitCode::FAILURE);
    assert!(text.contains("not approved"), "{text}");
    assert!(!dir.path().join("gh.log").exists(), "GitHub was asked");
}

/// One computer of a fleet: its own store and address, `gh` signed in to
/// the repository both work on.
#[cfg(unix)]
struct Machine {
    name: &'static str,
    store: Store,
    base: String,
    /// The trigger's webhook.
    path: &'static str,
}

#[cfg(unix)]
impl Machine {
    fn new(dir: &Path, name: &'static str, label: char) -> Self {
        let store = Store::open(&dir.join(name).join("state.db")).unwrap();
        // Its plan is not known yet, which tells nothing about its trigger.
        store
            .put_script(&ScriptRow {
                path: "/s/ci.luau".into(),
                name: "ci".into(),
                seen_at: 1,
                ..ScriptRow::default()
            })
            .unwrap();
        store.hook("/s/ci.luau", "main-ci", 1).unwrap();
        Self {
            name,
            store,
            base: format!(
                "https://{}.aaaabbbbccccdddd.zone.test/h/",
                label.to_string().repeat(10)
            ),
            path: "/s/ci.luau",
        }
    }

    fn hook(&self) -> crate::store::hooks::HookRow {
        self.store.hook(self.path, "main-ci", 1).unwrap()
    }

    fn host(&self) -> String {
        self.base
            .trim_start_matches("https://")
            .trim_end_matches("/h/")
            .to_owned()
    }

    /// What this computer knows with `others` in its fleet.
    fn knows(&self, others: &[&Machine]) -> crate::hooks::address::Known {
        use sheprd_remote_control::control::fleet::hook_labels::{Computer, Computers};
        crate::hooks::address::Known {
            base: Some(self.base.clone()),
            computers: Some(Computers {
                own: vec![self.host()],
                others: others
                    .iter()
                    .map(|other| Computer {
                        id: other.name.into(),
                        name: other.name.into(),
                        hosts: Some(vec![other.host()]),
                        connected: false,
                        offline_since_ms: Some(1_000),
                    })
                    .collect(),
            }),
        }
    }

    fn add(&self, gh: &Path, events: &[String], yes: bool) -> crate::Result<serde_json::Value> {
        let hook = self.hook();
        crate::cli::hooks::github::add(
            &self.store,
            Some(gh),
            &crate::cli::hooks::github::Adding {
                path: self.path,
                trigger: "main-ci",
                secret: &hook.secret,
                slug: "o/r",
                events,
                url: &format!("{}{}", self.base, hook.token),
                yes,
            },
            &soon,
        )
        .map(|(_, json)| json)
    }

    fn list(&self, gh: &Path, others: &[&Machine]) -> (String, serde_json::Value) {
        let known = self.knows(others);
        crate::cli::hooks::github::list(&self.store, Some(gh), "o/r", &known, &soon).unwrap()
    }

    fn rotate(&self, gh: &Path, secret: bool) -> crate::Result<(String, serde_json::Value)> {
        crate::cli::hooks::github::rotate(
            &self.store,
            Some(gh),
            &self.hook(),
            secret,
            Ok(self.base.clone()),
            Path::new(self.path),
        )
    }
}

#[cfg(unix)]
fn soon() -> sheprd_core_client::agent::Until<'static> {
    static STOP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    sheprd_core_client::agent::Until {
        deadline: std::time::Instant::now() + std::time::Duration::from_secs(20),
        stop: &STOP,
    }
}

/// A `gh` that keeps one repository's webhooks, a JSON file each, and
/// refuses to change any while `down` exists.
#[cfg(unix)]
fn repository_gh(dir: &Path) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let hooks = dir.join("hooks");
    fs::create_dir_all(&hooks).unwrap();
    let script = dir.join("gh");
    // GitHub masks a secret when it lists a webhook; `events` stay when a
    // PATCH leaves them out, which the tests read from the body kept.
    fs::write(
        &script,
        format!(
            r#"#!/bin/sh
cd '{dir}' || exit 1
method=$3; path=$4; id=${{path##*/}}
if [ "$method" != GET ] && [ -e down ]; then echo 'HTTP 502' >&2; exit 1; fi
case "$method" in
  GET) printf '['; sep=
    for file in hooks/*; do
      [ -e "$file" ] || continue
      printf '%s{{"id":%s,' "$sep" "${{file##*/}}"
      sed -e 's/^{{//' -e 's/"secret":"[^"]*"/"secret":"********"/' "$file"; sep=,
    done; printf ']' ;;
  POST) id=$(cat next 2>/dev/null || echo 11); echo $((id + 1)) > next
    cat > "hooks/$id"; echo "{{\"id\": $id}}" ;;
  PATCH) [ -e "hooks/$id" ] || {{ echo 'gh: Not Found (HTTP 404)' >&2; exit 1; }}
    cat > "hooks/$id" ;;
  DELETE) [ -e "hooks/$id" ] || {{ echo 'gh: Not Found (HTTP 404)' >&2; exit 1; }}
    rm "hooks/$id" ;;
esac
"#,
            dir = dir.display()
        ),
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    script
}

/// What the fake repository holds for webhook `id`.
#[cfg(unix)]
fn kept(dir: &Path, id: u64) -> serde_json::Value {
    serde_json::from_slice(&fs::read(dir.join(format!("hooks/{id}"))).unwrap()).unwrap()
}

#[cfg(unix)]
#[test]
fn two_computers_on_one_repository_are_named_and_removed_apart() {
    use crate::cli::hooks::github::remove_id;
    let events = ["push".to_owned()];
    // Removing from either side: its own from one, the other's from it.
    for remover_is_owner in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let gh = repository_gh(dir.path());
        let studio = Machine::new(dir.path(), "studio", 'a');
        let laptop = Machine::new(dir.path(), "laptop", 'b');
        assert_eq!(studio.add(&gh, &events, true).unwrap()["id"], 11);
        assert_eq!(laptop.add(&gh, &events, true).unwrap()["id"], 12);

        for (here, there, mine) in [(&studio, &laptop, 0), (&laptop, &studio, 1)] {
            let (text, json) = here.list(&gh, &[there]);
            let rows = json["hooks"].as_array().unwrap();
            assert_eq!(rows.len(), 2, "{json}");
            assert_eq!(rows[mine]["owner"], "this_computer");
            assert_eq!(rows[mine]["trigger"], "main-ci");
            assert_eq!(rows[1 - mine]["owner"], "fleet");
            assert_eq!(rows[1 - mine]["computer"], there.name);
            assert_eq!(rows[1 - mine]["offline_since"], 1);
            assert!(rows[1 - mine].get("url").is_none());
            assert!(
                text.contains(&format!(
                    "{} (offline since 1970-01-01T00:00:01Z)",
                    there.name
                )),
                "{text}"
            );
            assert!(!text.contains(&there.hook().token), "{text}");
        }
        // Out of the fleet, it is a Sheprd computer no one knows.
        assert_eq!(
            studio.list(&gh, &[]).1["hooks"][1]["owner"],
            serde_json::json!("unknown")
        );

        // The laptop's goes; the studio's stays, and stays recorded.
        let (remover, other) = if remover_is_owner {
            (&laptop, &studio)
        } else {
            (&studio, &laptop)
        };
        let known = remover.knows(&[other]);
        let remove = |yes| {
            remove_id(&remover.store, Some(&gh), "o/r", 12, yes, &known, &soon)
                .unwrap()
                .0
        };
        let who = if remover_is_owner {
            "this computer (main-ci)"
        } else {
            "laptop (offline"
        };
        let asked = remove(false);
        assert!(asked.contains("o/r") && asked.contains(who), "{asked}");
        assert!(dir.path().join("hooks/12").exists());
        remove(true);
        let (_, json) = studio.list(&gh, &[&laptop]);
        assert_eq!(json["hooks"].as_array().unwrap().len(), 1);
        assert_eq!(json["hooks"][0]["id"], 11);
        assert_eq!(json["hooks"][0]["owner"], "this_computer");
        assert_eq!(studio.hook().github, Some(("o/r".to_owned(), 11)));
        // Removed from afar, the laptop still records it, until it asks
        // GitHub; one recorded after it asked stays.
        if !remover_is_owner {
            let before = laptop.store.hooks().unwrap();
            assert_eq!(laptop.hook().github, Some(("o/r".to_owned(), 12)));
            laptop.list(&gh, &[&studio]);
            assert_eq!(laptop.hook().github, None);
            laptop
                .store
                .set_hook_github(laptop.path, "main-ci", Some(("o/r", 99)))
                .unwrap();
            let forgotten = laptop.store.forget_deleted_hooks("O/R", &before, &[]);
            assert!(forgotten.unwrap().is_empty());
        }
        // Adding again finds it gone and makes another.
        assert_eq!(laptop.add(&gh, &events, true).unwrap()["id"], 13);
        assert_eq!(laptop.hook().github, Some(("o/r".to_owned(), 13)));
    }
}

#[cfg(unix)]
#[test]
fn add_brings_a_webhook_that_drifted_back_in_line() {
    let dir = tempfile::tempdir().unwrap();
    let gh = repository_gh(dir.path());
    let studio = Machine::new(dir.path(), "studio", 'a');
    let events = ["workflow_run".to_owned()];
    studio.add(&gh, &events, true).unwrap();
    let hook = studio.hook();
    let drift = |recorded: bool| {
        let mut body = kept(dir.path(), 11);
        body["active"] = serde_json::json!(false);
        body["events"] = serde_json::json!(["push"]);
        body["config"]["secret"] = serde_json::json!("another");
        fs::write(dir.path().join("hooks/11"), body.to_string()).unwrap();
        if !recorded {
            studio
                .store
                .set_hook_github(studio.path, "main-ci", None)
                .unwrap();
        }
    };
    // Recorded by `add`, or only found by its URL, as one made by hand.
    for recorded in [true, false] {
        drift(recorded);
        let said = studio.add(&gh, &events, false).unwrap();
        assert_eq!(said["updated"], false);
        assert_eq!(
            said["differs"],
            serde_json::json!(["it sends other events", "it is turned off"])
        );
        assert_eq!(kept(dir.path(), 11)["active"], false);

        assert_eq!(studio.add(&gh, &events, true).unwrap()["updated"], true);
        let body = kept(dir.path(), 11);
        assert_eq!(body["active"], true);
        assert_eq!(body["events"], serde_json::json!(["workflow_run"]));
        assert_eq!(body["config"]["secret"], hook.secret.as_str());
        assert_eq!(studio.hook().github, Some(("o/r".to_owned(), 11)));
        assert!(!dir.path().join("hooks/12").exists());
    }
}

#[cfg(unix)]
#[test]
fn rotate_moves_githubs_webhook_and_recovers_when_github_fails() {
    let dir = tempfile::tempdir().unwrap();
    let gh = repository_gh(dir.path());
    let studio = Machine::new(dir.path(), "studio", 'a');
    let events = ["push".to_owned()];
    studio.add(&gh, &events, true).unwrap();
    let first = studio.hook();

    // The URL alone: GitHub is still given the secret, or it would drop it.
    let (text, json) = studio.rotate(&gh, false).unwrap();
    let second = studio.hook();
    assert_ne!(second.token, first.token);
    assert_eq!(second.secret, first.secret);
    assert!(!second.github_pending);
    assert_eq!(json["github_updated"], true);
    assert!(!text.contains(&second.secret), "{text}");
    let config = kept(dir.path(), 11)["config"].clone();
    assert_eq!(config["url"], format!("{}{}", studio.base, second.token));
    assert_eq!(config["secret"], second.secret.as_str());
    assert_eq!(studio.store.hook_by_token(&first.token).unwrap(), None);

    // GitHub fails halfway: the old URL is shut all the same, and what is
    // left to do is kept and said.
    fs::write(dir.path().join("down"), "").unwrap();
    let error = studio.rotate(&gh, true).unwrap_err().to_string();
    assert!(error.contains("hooks github add"), "{error}");
    let third = studio.hook();
    assert_ne!(third.token, second.token);
    assert_ne!(third.secret, second.secret);
    assert!(third.github_pending);
    assert!(!error.contains(&third.secret), "{error}");
    let (text, json) = studio.list(&gh, &[]);
    assert_eq!(json["hooks"][0]["trigger"], "main-ci");
    assert_eq!(json["hooks"][0]["out_of_date"], true);
    assert!(text.contains("main-ci, old URL"), "{text}");

    fs::remove_file(dir.path().join("down")).unwrap();
    // A PATCH that left the events out took them from this fake.
    studio.add(&gh, &events, true).unwrap();
    assert!(!studio.hook().github_pending);
    let config = kept(dir.path(), 11)["config"].clone();
    assert_eq!(config["url"], format!("{}{}", studio.base, third.token));
    assert_eq!(config["secret"], third.secret.as_str());

    // Gone from GitHub: said, and forgotten.
    fs::remove_file(dir.path().join("hooks/11")).unwrap();
    assert_eq!(
        studio.rotate(&gh, false).unwrap().1["github_updated"],
        false
    );
    assert_eq!(studio.hook().github, None);
}

#[cfg(unix)]
#[test]
fn rotate_changes_nothing_when_github_could_not_be_given_the_url() {
    let dir = tempfile::tempdir().unwrap();
    let gh = repository_gh(dir.path());
    let studio = Machine::new(dir.path(), "studio", 'a');
    let off = || Err(crate::hooks::address::Unready::Off);
    let rotate = |base| {
        crate::cli::hooks::github::rotate(
            &studio.store,
            Some(&gh),
            &studio.hook(),
            true,
            base,
            Path::new(studio.path),
        )
    };
    // With no GitHub webhook, a path is enough.
    let before = studio.hook();
    rotate(off()).unwrap();
    assert_ne!(studio.hook().token, before.token);
    studio.add(&gh, &[], true).unwrap();
    let before = studio.hook();
    assert!(rotate(off()).is_err());
    assert_eq!(studio.hook(), before);
}
