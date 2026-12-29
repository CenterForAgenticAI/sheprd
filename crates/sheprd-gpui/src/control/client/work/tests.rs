#![allow(clippy::unwrap_used, clippy::expect_used)]
use super::*;
use std::path::Path;

#[cfg(unix)]
mod checkout;
mod library_commands;
mod memory_commands;
mod memory_lines;

#[test]
fn notes_name_their_repository_by_its_directory() {
    assert_eq!(repository_name("/src/app/.git"), "app");
    assert_eq!(repository_name("/src/app/.git/"), "app");
    assert_eq!(repository_name("/srv/repos/tool.git"), "tool.git");
    assert_eq!(repository_name("/"), "/");
    assert_eq!(
        describe_note(&NoteInfo {
            host: "local".into(),
            repository: "/src/app/.git".into(),
            branch: "feature".into(),
            text: "waiting on review".into(),
        }),
        "feature (app, local): waiting on review"
    );
}

#[test]
fn script_listings_show_first_lines_and_whole_scripts() {
    let root = Path::new("/src/app");
    let (text, json) = scripts::listing(root, None);
    assert_eq!(text, "No .herdr/worktree.toml in /src/app");
    assert_eq!(json["present"], false);
    let config = crate::worktree_scripts::Config::parse(
        b"[scripts]\nsetup = \"\"\"\n\nnpm ci\ncp ../.env .\n\"\"\"\nrun = \"npm run dev\"\n",
    )
    .unwrap();
    let (text, json) = scripts::listing(root, Some(&config));
    assert_eq!(
        text,
        "setup   npm ci ...\nrun     npm run dev\narchive (none)"
    );
    assert_eq!(json["scripts"]["setup"], "\nnpm ci\ncp ../.env .\n");
    assert_eq!(json["scripts"]["run"], "npm run dev");
    assert_eq!(json["scripts"]["archive"], serde_json::Value::Null);
    assert_eq!(json["digest"], config.digest.as_str());
}

#[test]
fn a_mute_says_what_silences_the_worktree() {
    let mute = |muted, host_muted| MuteInfo {
        backend: None,
        host: "studio".into(),
        workspace: "herdr".into(),
        muted,
        host_muted,
    };
    assert_eq!(describe_mute(&mute(true, false)), "herdr is muted");
    assert_eq!(describe_mute(&mute(false, false)), "herdr is not muted");
    assert_eq!(
        describe_mute(&mute(false, true)),
        "herdr is silent because its host studio is muted"
    );
    assert_eq!(
        describe_mute(&mute(true, true)),
        "herdr is muted, and so is its host studio"
    );
}

#[test]
fn progress_reads_as_the_space_then_how_far_it_has_come() {
    let info = |state: Option<ProgressState>, label: Option<&str>| ProgressInfo {
        host: "local".into(),
        workspace: "herdr".into(),
        progress: state.map(|state| crate::control::protocol::work::Progress {
            state,
            label: label.map(str::to_owned),
        }),
    };
    assert_eq!(
        describe_progress(&info(None, None)),
        "herdr shows no progress"
    );
    assert_eq!(
        describe_progress(&info(
            Some(ProgressState::Running { percent: 15 }),
            Some("Running tests")
        )),
        "herdr: 15%, Running tests"
    );
    assert_eq!(
        describe_progress(&info(Some(ProgressState::Busy), None)),
        "herdr: busy"
    );
    assert_eq!(
        describe_progress(&info(
            Some(ProgressState::Failed { percent: Some(42) }),
            None
        )),
        "herdr: failed at 42%"
    );
}

#[test]
fn a_worktree_made_on_another_host_is_not_watched_here() {
    let made = |host: &str| WorktreeInfo {
        host: host.to_owned(),
        workspace: "w1".to_owned(),
        path: "/work/fix-relay".to_owned(),
        branch: None,
        linked: true,
        shared_checkout: None,
    };
    // Without `--host` it is where the caller is, whatever that is called.
    assert!(on_this_computer(&made("local"), false));
    assert!(on_this_computer(&made("local:work"), false));
    assert!(on_this_computer(&made("local"), true));
    assert!(!on_this_computer(&made("ssh:build"), true));
}
