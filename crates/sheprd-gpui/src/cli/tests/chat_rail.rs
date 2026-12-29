use super::*;
use control::{ChatCommand, ChatRailCommand, ControlCommand, PanelSource, RailTarget};
use sheprd_chat_protocol::{RailAction, RailComponent, RailError, RailPanel, RailTone, RailWhen};

const PR: &str = "https://github.com/o/r/pull/7";

fn parse(args: &[&str]) -> Result<ChatRailCommand, CliError> {
    let mut all = vec!["chat", "rail"];
    all.extend_from_slice(args);
    match LaunchOptions::parse(all)?.mode {
        LaunchMode::Control(invocation) => match invocation.command {
            ControlCommand::Chat(ChatCommand::Rail(command)) => Ok(command),
            command => panic!("{command:?}"),
        },
        mode => panic!("{mode:?}"),
    }
}

fn built(args: &[&str]) -> RailPanel {
    match parse(args).unwrap() {
        ChatRailCommand::Upsert {
            panel: PanelSource::Built(panel),
            ..
        } => *panel,
        command => panic!("{command:?}"),
    }
}

fn worktree(cwd: Option<&str>) -> RailTarget {
    RailTarget {
        cwd: cwd.map(Into::into),
        worktree: true,
        pane: None,
    }
}

#[test]
fn targets_parse_before_or_after_the_verb() {
    let list = |target| ChatRailCommand::List { target };
    assert_eq!(parse(&[]).unwrap(), list(RailTarget::default()));
    assert_eq!(parse(&["--worktree"]).unwrap(), list(worktree(None)));
    for args in [["list", "--cwd", "/tmp/wt"], ["--cwd", "/tmp/wt", "list"]] {
        assert_eq!(parse(&args).unwrap(), list(worktree(Some("/tmp/wt"))));
    }
    assert_eq!(
        parse(&["remove", "qa", "--pane", "w1:p2"]).unwrap(),
        ChatRailCommand::Remove {
            id: "qa".into(),
            target: RailTarget {
                pane: Some("w1:p2".into()),
                ..RailTarget::default()
            },
        }
    );
    assert!(matches!(
        parse(&["--pane", "w1:p2", "--cwd", "/tmp"]),
        Err(CliError::Conflicting("--pane", "--cwd"))
    ));
    assert!(matches!(
        parse(&["remove", "bad id!"]),
        Err(CliError::InvalidValue("ID"))
    ));
}

#[test]
fn json_sources_are_kept_as_given_and_take_no_panel_flags() {
    for source in ["-", "@panel.json", r#"{"id":"a","title":"A"}"#] {
        for verb in ["add", "upsert", "set"] {
            assert_eq!(
                parse(&[verb, source, "--worktree"]).unwrap(),
                ChatRailCommand::Upsert {
                    panel: PanelSource::Json(source.into()),
                    target: worktree(None),
                }
            );
        }
    }
    assert!(matches!(
        parse(&["add", "-", "--text", "hi"]),
        Err(CliError::Conflicting("--text", "panel JSON"))
    ));
    assert!(matches!(
        parse(&["list", "--title", "hi"]),
        Err(CliError::Conflicting("--title", _))
    ));
}

#[test]
fn flags_build_a_panel_in_the_order_given() {
    let panel = built(&[
        "add",
        "deploy",
        "--title",
        "Deploy",
        "--badge",
        "success:live",
        "--pinned",
        "--progress",
        "Steps=3/5",
        "--row",
        "Host=web-1",
        "--row",
        "Query=a=b",
        "--item",
        "danger:Disk full",
        "--item",
        "Note: plain",
        "--done",
        "Build",
        "--todo",
        "Ship",
        "--log",
        "ok",
        "--text",
        "Done soon",
    ]);
    assert!(panel.pinned);
    assert_eq!(panel.badge.unwrap().tone, RailTone::Success);
    let [
        RailComponent::Progress(progress),
        RailComponent::Kv { rows },
        RailComponent::List { items, .. },
        RailComponent::Checklist { items: checks, .. },
        RailComponent::Log { .. },
        RailComponent::Text { .. },
    ] = panel.body.as_slice()
    else {
        panic!("{:?}", panel.body);
    };
    assert_eq!((progress.value, progress.max), (Some(3), 5));
    assert_eq!(progress.label.as_deref(), Some("Steps"));
    assert_eq!(rows[1].value, "a=b");
    assert_eq!(
        (items[0].dot, items[0].title.as_str()),
        (RailTone::Danger, "Disk full")
    );
    // A word that names no tone is text.
    assert_eq!(items[1].title, "Note: plain");
    assert!(checks[0].checked && !checks[1].checked);
    assert_ne!(checks[0].id, checks[1].id);
}

#[test]
fn buttons_take_actions_and_live_conditions() {
    let merge = format!("success:Merge=merge:{PR}");
    let ready = format!("pr_ready:{PR}");
    let below = format!("greptile_below:4:{PR}");
    let panel = built(&[
        "add",
        "ship",
        "--title",
        "Ship",
        "--button",
        &merge,
        "--when",
        &ready,
        "--button",
        "Fix=send:Fix a=b: now",
        "--when",
        &below,
        "--button",
        "Docs=https://example.com/?a=b",
        "--button",
        "Copy=copy:x",
        "--button",
        "Ask=draft:Why?",
    ]);
    // A fifth button starts a second row.
    let [
        RailComponent::Actions { buttons },
        RailComponent::Actions { buttons: second },
    ] = panel.body.as_slice()
    else {
        panic!("{:?}", panel.body);
    };
    assert_eq!(buttons[0].tone, RailTone::Success);
    assert_eq!(
        buttons[0].action,
        RailAction::MergePullRequest { url: PR.into() }
    );
    assert_eq!(buttons[0].when, [RailWhen::PrReady { url: PR.into() }]);
    assert_eq!(
        buttons[1].action,
        RailAction::Send {
            prompt: "Fix a=b: now".into()
        }
    );
    assert_eq!(
        buttons[1].when,
        [RailWhen::GreptileBelow {
            url: PR.into(),
            score: 4
        }]
    );
    assert_eq!(
        buttons[2].action,
        RailAction::OpenUrl {
            url: "https://example.com/?a=b".into()
        }
    );
    assert_eq!(second.len(), 1);
}

#[test]
fn a_bad_panel_is_refused_before_anything_is_reached() {
    let bad = |flags: &[&str]| {
        let mut args = vec!["add", "p", "--title", "P"];
        args.extend_from_slice(flags);
        parse(&args).unwrap_err()
    };
    assert!(matches!(
        parse(&["add", "p", "--text", "hi"]),
        Err(CliError::MissingArgument { .. })
    ));
    for value in ["6/5", "x", "101", "1/0"] {
        assert_eq!(
            bad(&["--progress", value]),
            CliError::InvalidValue("--progress")
        );
    }
    for value in ["Go", "Go=run:rm", "Go=http://example.com"] {
        assert_eq!(
            bad(&["--button", value]),
            CliError::InvalidValue("--button")
        );
    }
    assert!(matches!(
        bad(&["--when", "pr_ready:x"]),
        CliError::InvalidValue(_)
    ));
    assert_eq!(
        bad(&["--button", "Go=merge:https://example.com/7"]),
        CliError::RailPanel(RailError::InvalidPullRequest)
    );
}

#[test]
fn prs_ready_turns_on_with_addresses_and_ends_without() {
    use sheprd_chat_protocol::prs_ready::State;
    let prs_ready = |state, urls: &[&str], pane: Option<&str>| ChatRailCommand::PrsReady {
        state,
        urls: urls.iter().map(|&url| url.to_owned()).collect(),
        pane: pane.map(Into::into),
    };
    assert_eq!(
        parse(&["prs-ready"]).unwrap(),
        prs_ready(State::On, &[], None)
    );
    for args in [&["prs-ready", PR][..], &["prs-ready", "on", PR]] {
        assert_eq!(parse(args).unwrap(), prs_ready(State::On, &[PR], None));
    }
    assert_eq!(
        parse(&["prs-ready", "done", "--pane", "w1:p2"]).unwrap(),
        prs_ready(State::Done, &[], Some("w1:p2"))
    );
    assert_eq!(
        parse(&["prs-ready", "stop"]).unwrap(),
        prs_ready(State::Stopped, &[], None)
    );
    assert!(parse(&["prs-ready", "stop", PR]).is_err());
    assert!(parse(&["prs-ready", "--worktree"]).is_err());
    assert!(parse(&["prs-ready", "--title", "Mine"]).is_err());
}
