use super::*;
use crate::cli::control::{ControlCommand, ShareCommand};
use crate::control::protocol::share::{DispatchRequest, DispatchTarget, NewWorktreeTarget};

#[test]
fn share_catalog_parses_default_and_explicit_verb() {
    for args in [vec!["share"], vec!["share", "catalog", "--json"]] {
        let parsed = LaunchOptions::parse(args).unwrap();
        let LaunchMode::Control(inv) = parsed.mode else {
            panic!("expected control mode");
        };
        assert_eq!(inv.command, ControlCommand::Share(ShareCommand::Catalog));
    }
    assert!(LaunchOptions::parse(["share", "catalog", "--bogus"]).is_err());
    assert!(LaunchOptions::parse(["share", "unknown"]).is_err());
}

#[test]
fn share_dispatch_parses_worktree_and_existing_chat_targets() {
    let parsed = LaunchOptions::parse([
        "share",
        "dispatch",
        "--host",
        "studio",
        "--project",
        "/srv/app",
        "--branch",
        "fix/header",
        "--title",
        "Header fix",
        "--agent",
        "codex",
        "--model",
        "gpt-5.4",
        "--thought",
        "high",
        "--mode",
        "plan",
        "--auto-accept",
        "--no-focus",
        "--prompt",
        "Align the icons",
    ])
    .unwrap();
    let LaunchMode::Control(inv) = parsed.mode else {
        panic!("expected control mode");
    };
    assert_eq!(
        inv.command,
        ControlCommand::Share(ShareCommand::Dispatch(Box::new(DispatchRequest {
            target: DispatchTarget::NewWorktree(Box::new(NewWorktreeTarget {
                host_id: "studio".into(),
                project_path: "/srv/app".into(),
                branch: "fix/header".into(),
                title: Some("Header fix".into()),
                agent: "codex".into(),
                model: Some("gpt-5.4".into()),
                model_option: None,
                thought_level: Some("high".into()),
                thought_option: None,
                mode: Some("plan".into()),
                mode_option: None,
                auto_accept: true,
            })),
            prompt: "Align the icons".into(),
            attachments: vec![],
            focus: false,
        })))
    );

    let existing =
        LaunchOptions::parse(["share", "dispatch", "--pane", "p42", "Check", "this"]).unwrap();
    let LaunchMode::Control(inv) = existing.mode else {
        panic!("expected control mode");
    };
    assert_eq!(
        inv.command,
        ControlCommand::Share(ShareCommand::Dispatch(Box::new(DispatchRequest {
            target: DispatchTarget::ExistingChat {
                host_id: crate::endpoint::LOCAL.into(),
                pane_id: "p42".into(),
            },
            prompt: "Check this".into(),
            attachments: vec![],
            focus: true,
        })))
    );
}

#[test]
fn share_dispatch_rejects_conflicting_or_missing_arguments() {
    assert!(LaunchOptions::parse(["share", "dispatch", "--prompt", "hi"]).is_err());
    assert!(LaunchOptions::parse(["share", "dispatch", "--pane", "p1"]).is_err());
    assert!(
        LaunchOptions::parse([
            "share",
            "dispatch",
            "--pane",
            "p1",
            "--project",
            "/tmp/repo",
            "--prompt",
            "hi",
        ])
        .is_err()
    );
    assert!(
        LaunchOptions::parse([
            "share", "dispatch", "--pane", "p1", "--prompt", "hi", "there",
        ])
        .is_err()
    );
    assert!(
        LaunchOptions::parse([
            "share",
            "dispatch",
            "--pane",
            "p1",
            "--image",
            "/tmp/1.png",
            "--image",
            "/tmp/2.png",
            "--image",
            "/tmp/3.png",
            "--image",
            "/tmp/4.png",
            "--image",
            "/tmp/5.png",
        ])
        .is_err()
    );
}
