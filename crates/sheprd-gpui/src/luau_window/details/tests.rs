use super::*;
use std::process::Command;

#[test]
fn numstat_ignores_git_warnings_before_the_first_record() {
    let counts = parse_counts("warning: LF will be replaced by CRLF\n2\t1\tREADME.md\0");
    assert_eq!(counts.get("README.md"), Some(&("2".into(), "1".into())));
}

#[test]
fn parent_lists_child_repositories_and_reads_only_the_selected_checkout() -> anyhow::Result<()> {
    let tmp = tempfile::tempdir()?;
    for name in ["alpha", "beta"] {
        let dir = tmp.path().join(name);
        fs::create_dir(&dir)?;
        let status = Command::new("git").arg("init").arg(&dir).output()?;
        assert!(status.status.success());
        fs::write(dir.join(name), "untracked")?;
    }
    let scope = tmp.path().to_string_lossy();
    let selected = tmp.path().join("beta");
    let state = snapshot(&scope, &selected.to_string_lossy(), "alpha");
    assert_eq!(state["git"]["changes"][0]["path"], "beta");
    assert_eq!(state["files"][0]["name"], "alpha");
    assert!(snapshot(&scope, "", "..")["files"].is_null());
    Ok(())
}

#[test]
fn files_show_numstat_for_a_repository_nested_in_the_focused_folder() -> anyhow::Result<()> {
    let tmp = tempfile::tempdir()?;
    let repo = tmp.path().join("Chrome");
    fs::create_dir(&repo)?;
    let output = Command::new("git").arg("init").arg(&repo).output()?;
    assert!(output.status.success());
    fs::write(repo.join("README.md"), "before\n")?;
    for args in [vec!["add", "README.md"], vec!["commit", "-m", "initial"]] {
        let mut command = Command::new("git");
        command.arg("-C").arg(&repo);
        if args[0] == "commit" {
            command.args([
                "-c",
                "user.name=Sheprd test",
                "-c",
                "user.email=test@example.com",
            ]);
        }
        let output = command.args(args).output()?;
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    fs::write(repo.join("README.md"), "after\nnew line\n")?;

    let state = snapshot(
        &tmp.path().to_string_lossy(),
        &repo.to_string_lossy(),
        "Chrome",
    );
    let file = &state["files"][0];
    assert_eq!(file["name"], "README.md");
    assert_eq!(file["added"], "2", "{state}");
    assert_eq!(file["removed"], "1", "{state}");
    assert_eq!(state["git"]["log"][0]["subject"], "initial", "{state}");
    assert_eq!(state["git"]["log"][0]["parents"], json!([]), "{state}");
    assert!(state["git"]["log"][0]["sha"].is_string(), "{state}");
    Ok(())
}

#[test]
fn files_use_the_browsed_repository_even_when_git_selects_another() -> anyhow::Result<()> {
    let tmp = tempfile::tempdir()?;
    for name in ["alpha", "beta"] {
        let repo = tmp.path().join(name);
        fs::create_dir(&repo)?;
        assert!(
            Command::new("git")
                .arg("init")
                .arg(&repo)
                .status()?
                .success()
        );
        fs::write(repo.join("readme"), "before\n")?;
        assert!(
            Command::new("git")
                .arg("-C")
                .arg(&repo)
                .args(["add", "readme"])
                .status()?
                .success()
        );
        assert!(
            Command::new("git")
                .arg("-C")
                .arg(&repo)
                .args([
                    "-c",
                    "user.name=Sheprd test",
                    "-c",
                    "user.email=test@example.com",
                    "commit",
                    "-m",
                    "initial"
                ])
                .status()?
                .success()
        );
        fs::write(repo.join("readme"), "after\nnew\n")?;
    }
    let state = snapshot(
        &tmp.path().to_string_lossy(),
        &tmp.path().join("alpha").to_string_lossy(),
        "beta",
    );
    assert_eq!(state["files"][0]["added"], "2", "{state}");
    assert_eq!(state["files"][0]["removed"], "1", "{state}");
    Ok(())
}

#[test]
fn files_keep_counts_beyond_the_shortened_change_list() -> anyhow::Result<()> {
    let tmp = tempfile::tempdir()?;
    let repo = tmp.path();
    assert!(
        Command::new("git")
            .arg("init")
            .arg(repo)
            .status()?
            .success()
    );
    for index in 0..201 {
        fs::write(repo.join(format!("file-{index:03}")), "before\n")?;
    }
    assert!(
        Command::new("git")
            .arg("-C")
            .arg(repo)
            .args(["add", "."])
            .status()?
            .success()
    );
    assert!(
        Command::new("git")
            .arg("-C")
            .arg(repo)
            .args([
                "-c",
                "user.name=Sheprd test",
                "-c",
                "user.email=test@example.com",
                "commit",
                "-qm",
                "initial"
            ])
            .status()?
            .success()
    );
    for index in 0..201 {
        fs::write(repo.join(format!("file-{index:03}")), "after\nnew\n")?;
    }
    let state = snapshot(&repo.to_string_lossy(), "", "");
    assert_eq!(state["git"]["changes"].as_array().map(Vec::len), Some(200));
    let last = state["files"]
        .as_array()
        .and_then(|files| files.iter().find(|file| file["name"] == "file-200"))
        .ok_or_else(|| anyhow::anyhow!("last file"))?;
    assert_eq!(last["added"], "2");
    assert_eq!(last["removed"], "1");
    Ok(())
}

#[test]
fn reveal_paths_stay_inside_the_focused_folder() -> anyhow::Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = tmp.path().join("project");
    fs::create_dir(&root)?;
    fs::write(root.join("README.md"), "contents")?;
    fs::write(tmp.path().join("outside.txt"), "outside")?;
    let expected = root.canonicalize()?.join("README.md");
    assert_eq!(reveal_target(&root, "README.md"), Some(expected));
    assert_eq!(reveal_target(&root, "../outside.txt"), None);
    Ok(())
}

#[test]
fn another_focused_folder_is_read_at_once_and_an_unchanged_one_every_refresh() {
    let mut details = Details::default();
    let start = Instant::now();
    let alpha = Some("/alpha".to_owned());
    assert!(details.due(alpha.clone(), start));
    details.read_at = Some(start);
    details.repository = "/alpha/repo".into();
    details.directory = "src".into();

    let soon = start + Duration::from_millis(250);
    assert!(!details.due(alpha.clone(), soon));
    // A click on another worktree must not wait for the refresh.
    assert!(details.due(Some("/beta".to_owned()), soon));
    assert_eq!(details.current.as_deref(), Some("/beta"));
    assert!(details.repository.is_empty() && details.directory.is_empty());

    details.read_at = Some(soon);
    assert!(!details.due(Some("/beta".to_owned()), soon + REFRESH / 2));
    assert!(details.due(Some("/beta".to_owned()), soon + REFRESH));
}
