use super::*;
use std::process::Command;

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
