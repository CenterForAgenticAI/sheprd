use super::*;
use crate::control::protocol::work::{ClosedFilter, ClosedForget};

fn space(args: &[&str]) -> Result<control::SpaceCommand, ()> {
    let words = std::iter::once("space").chain(args.iter().copied());
    match LaunchOptions::parse(words).map_err(|_| ())?.mode {
        LaunchMode::Control(invocation) => match invocation.command {
            control::ControlCommand::Space(command) => Ok(command),
            other => panic!("not a space command: {other:?}"),
        },
        _ => panic!("control command"),
    }
}

/// `path` as the command line makes it absolute: on Windows, on the
/// current drive.
fn absolute(path: &str) -> String {
    std::path::absolute(path)
        .unwrap()
        .to_string_lossy()
        .into_owned()
}

#[test]
fn closed_spaces_list_with_optional_filters() {
    for args in [&["closed"][..], &["closed", "list"]] {
        assert_eq!(
            space(args),
            Ok(control::SpaceCommand::ClosedList(ClosedFilter::default()))
        );
    }
    assert_eq!(
        space(&[
            "closed",
            "--repo",
            "/work/repo",
            "list",
            "--gone",
            "--merged"
        ]),
        Ok(control::SpaceCommand::ClosedList(ClosedFilter {
            repo: Some(absolute("/work/repo")),
            gone: true,
            merged: true,
        }))
    );
    let options = LaunchOptions::parse(["space", "closed", "--json", "--window", "3"]).unwrap();
    let LaunchMode::Control(invocation) = options.mode else {
        panic!("control command")
    };
    assert!(invocation.json);
    assert_eq!(invocation.window, Some(3));
}

#[test]
fn a_relative_repo_is_made_absolute() {
    let Ok(control::SpaceCommand::ClosedList(filter)) = space(&["closed", "--repo", "repo"]) else {
        panic!("list")
    };
    let repo = filter.repo.unwrap();
    assert!(std::path::Path::new(&repo).is_absolute(), "{repo}");
    assert!(repo.ends_with("repo"), "{repo}");
}

#[test]
fn closed_spaces_are_forgotten_by_id_filter_or_all() {
    assert_eq!(
        space(&["closed", "forget", "closed-project-1", "closed-project-2"]),
        Ok(control::SpaceCommand::ClosedForget(ClosedForget {
            ids: vec!["closed-project-1".into(), "closed-project-2".into()],
            ..ClosedForget::default()
        }))
    );
    assert_eq!(
        space(&[
            "closed",
            "forget",
            "--gone",
            "--repo",
            "/work/repo",
            "--dry-run"
        ]),
        Ok(control::SpaceCommand::ClosedForget(ClosedForget {
            filter: ClosedFilter {
                repo: Some(absolute("/work/repo")),
                gone: true,
                merged: false,
            },
            dry_run: true,
            ..ClosedForget::default()
        }))
    );
    assert_eq!(
        space(&["closed", "forget", "--all"]),
        Ok(control::SpaceCommand::ClosedForget(ClosedForget {
            all: true,
            ..ClosedForget::default()
        }))
    );
}

#[test]
fn ambiguous_or_empty_forgets_are_refused() {
    for args in [
        &["closed", "forget"][..],
        &["closed", "forget", "--dry-run"],
        &["closed", "forget", "closed-project-1", "--gone"],
        &["closed", "forget", "closed-project-1", "--all"],
        &["closed", "forget", "--all", "--merged"],
        &["closed", "list", "--all"],
        &["closed", "list", "--dry-run"],
        &["closed", "list", "extra"],
        &["closed", "remove"],
        &["closed", "--repo"],
        &["open"],
        &[],
    ] {
        assert!(space(args).is_err(), "{args:?}");
    }
}
