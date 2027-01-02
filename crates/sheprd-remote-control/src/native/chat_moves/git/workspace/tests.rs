use super::*;

fn fixture() -> anyhow::Result<(tempfile::TempDir, Resolved)> {
    let temp = tempfile::tempdir()?;
    let cwd = temp.path().canonicalize()?.join("repo");
    fs::create_dir(&cwd)?;
    let git = Git::at(&cwd);
    git.text(&["init", "-b", "main"])?;
    git.text(&["config", "user.name", "Fixture"])?;
    git.text(&["config", "user.email", "test@example.invalid"])?;
    git.text(&["config", "commit.gpgsign", "false"])?;
    fs::write(cwd.join("tracked"), "base")?;
    fs::write(cwd.join(".gitignore"), ".env\nignored\n")?;
    git.text(&["add", "."])?;
    git.text(&["commit", "-m", "base"])?;
    let path = cwd.to_str().ok_or(Error::Repository)?;
    Ok((temp, claim::resolve(path, "main")?))
}

#[test]
fn fork_current_is_private_and_leaves_parent_untouched() -> anyhow::Result<()> {
    let (temp, source) = fixture()?;
    let cwd = Path::new(&source.toplevel);
    let git = Git::at(cwd);
    fs::write(cwd.join("tracked"), "staged")?;
    git.text(&["add", "tracked"])?;
    fs::write(cwd.join("tracked"), "working")?;
    for file in [".env", "ignored", "untracked"] {
        fs::write(cwd.join(file), "password=synthetic")?;
    }
    let index = fs::read(source.git_dir.join("index"))?;
    let workspace = GitWorkspace {
        root: temp.path().join("worktrees"),
    };
    let child = workspace.materialize(&source, Files::CurrentTracked, |_| Ok(()))?;
    assert_eq!(fs::read_to_string(child.path.join("tracked"))?, "working");
    assert_eq!(Git::at(&child.path).text(&["show", ":tracked"])?, "base");
    for file in [".env", "ignored", "untracked"] {
        assert!(!child.path.join(file).exists());
    }
    fs::write(child.path.join("tracked"), "child")?;
    assert_eq!(fs::read_to_string(cwd.join("tracked"))?, "working");
    assert_eq!(fs::read(source.git_dir.join("index"))?, index);
    assert_eq!(git.text(&["symbolic-ref", "--short", "HEAD"])?, "main");
    Ok(())
}

#[test]
fn fork_rejects_unsafe_changes_before_creating_a_branch() -> anyhow::Result<()> {
    let (temp, source) = fixture()?;
    let cwd = Path::new(&source.toplevel);
    let root = temp.path().join("worktrees");
    fs::write(cwd.join("tracked"), "password=synthetic")?;
    assert!(matches!(
        create(&source, &root, None, |_| Ok(())),
        Err(Error::Sensitive)
    ));
    fs::write(cwd.join("tracked"), "base")?;
    fs::write(cwd.join(".env"), "synthetic")?;
    Git::at(cwd).text(&["add", "-f", ".env"])?;
    assert!(matches!(
        create(&source, &root, None, |_| Ok(())),
        Err(Error::Sensitive)
    ));
    assert!(!root.exists());
    Ok(())
}

#[cfg(unix)]
#[test]
fn fork_turn_requires_a_unique_adjacent_link_and_uses_its_exact_files() -> anyhow::Result<()> {
    let (temp, source) = fixture()?;
    let cwd = Path::new(&source.toplevel);
    let git = Git::at(cwd);
    let key = TurnKey { chat: 1, entry: 5 };
    let workspace = GitWorkspace {
        root: temp.path().join("worktrees"),
    };
    let fork = || workspace.materialize(&source, Files::After(key), |_| Ok(()));
    assert!(fork().is_err());
    assert!(!workspace.root.exists());
    let hash = String::from_utf8(git.run(&["hash-object", "--stdin"], b"main", 100)?)?;
    let namespace = format!("refs/herdr-gpui/checkpoints/{}/", hash.trim());
    let before = git.text(&[
        "commit-tree",
        "HEAD^{tree}",
        "-p",
        "HEAD",
        "-m",
        "start\n\nHerdr-Branch: main",
    ])?;
    git.text(&["update-ref", &format!("{namespace}10"), &before])?;
    fs::write(cwd.join("tracked"), "after")?;
    fs::write(cwd.join("new"), "new file")?;
    git.text(&["add", "."])?;
    let message = format!(
        "end\n\nHerdr-Branch: main\nSheprd-Turn: {:032x} 5 10",
        key.chat
    );
    let after = git.text(&[
        "commit-tree",
        &git.text(&["write-tree"])?,
        "-p",
        "HEAD",
        "-m",
        &message,
    ])?;
    git.text(&["update-ref", &format!("{namespace}20"), &after])?;
    fs::write(cwd.join("tracked"), "later")?;
    let rewind = || workspace.materialize(&source, Files::Before(key, before.clone()), |_| Ok(()));
    assert!(
        workspace
            .materialize(&source, Files::Before(key, after.clone()), |_| Ok(()))
            .is_err()
    );
    let earlier = rewind()?;
    assert_eq!(fs::read_to_string(earlier.path.join("tracked"))?, "base");
    assert!(!earlier.path.join("new").exists());
    let child = fork()?;
    assert_eq!(fs::read_to_string(child.path.join("tracked"))?, "after");
    assert_eq!(fs::read_to_string(child.path.join("new"))?, "new file");
    assert_eq!(fs::read_to_string(cwd.join("tracked"))?, "later");
    assert_eq!(
        Git::at(&child.path).text(&["rev-parse", "HEAD"])?,
        git.text(&["rev-parse", "HEAD"])?
    );
    git.text(&["update-ref", &format!("{namespace}15"), &before])?;
    assert!(fork().is_err());
    assert!(rewind().is_err());
    Ok(())
}

#[test]
fn private_write_fails_before_registering_a_checkout() -> anyhow::Result<()> {
    let (temp, source) = fixture()?;
    let git = Git::at(Path::new(&source.toplevel));
    let root = temp.path().join("worktrees");
    let before = git.text(&["worktree", "list", "--porcelain"])?;
    let result = create(&source, &root, None, |path| {
        assert!(!path.exists());
        Err(sheprd_chat_protocol::thread::Error::Size)
    });
    assert!(matches!(result, Err(Error::Thread(_))));
    assert_eq!(git.text(&["worktree", "list", "--porcelain"])?, before);
    assert!(git.text(&["branch", "--list", "chat-fork-*"])?.is_empty());
    Ok(())
}

#[test]
fn rollback_protects_edits_and_ignored_files_and_removes_only_our_branch() -> anyhow::Result<()> {
    let (temp, source) = fixture()?;
    let git = Git::at(Path::new(&source.toplevel));
    let base = git.text(&["rev-parse", "HEAD"])?;
    let child = create(&source, &temp.path().join("worktrees"), None, |_| Ok(()))?;
    let remove = || remove_unused(&git, &child.path, &child.branch, &base, &git);
    fs::write(child.path.join("tracked"), "edited")?;
    assert!(remove().is_err());
    assert_eq!(fs::read_to_string(child.path.join("tracked"))?, "edited");
    fs::write(child.path.join("tracked"), "base")?;
    fs::write(child.path.join("ignored"), "keep")?;
    assert!(remove().is_err());
    assert_eq!(fs::read_to_string(child.path.join("ignored"))?, "keep");
    fs::remove_file(child.path.join("ignored"))?;
    remove()?;
    assert!(!child.path.exists());
    assert!(git.text(&["branch", "--list", &child.branch])?.is_empty());
    assert_eq!(git.text(&["rev-parse", "main"])?, base);
    Ok(())
}

#[test]
fn rollback_of_partial_population_checks_the_private_index() -> anyhow::Result<()> {
    let (temp, source) = fixture()?;
    let git = Git::at(Path::new(&source.toplevel));
    let base = git.text(&["rev-parse", "HEAD"])?;
    let path = temp.path().canonicalize()?.join("partial");
    git.text(&[
        "worktree",
        "add",
        "--no-checkout",
        "-b",
        "partial",
        "--",
        path.to_str().ok_or(Error::Repository)?,
        &base,
    ])?;
    let scratch = tempfile::tempdir()?;
    fs::create_dir(scratch.path().join("objects"))?;
    let objects = Path::new(&source.common_dir).join("objects");
    let snapshot = Git {
        cwd: &path,
        scratch: Some((scratch.path(), &objects)),
    };
    snapshot.text(&["read-tree", &base])?;
    snapshot.text(&["checkout-index", "--index", "tracked"])?;
    assert!(!path.join(".gitignore").exists());
    let remove = || remove_unused(&git, &path, "partial", &base, &snapshot);
    fs::write(path.join("tracked"), "someone changed this")?;
    assert!(remove().is_err());
    assert_eq!(
        fs::read_to_string(path.join("tracked"))?,
        "someone changed this"
    );
    fs::remove_file(path.join("tracked"))?;
    snapshot.text(&["checkout-index", "--index", "tracked"])?;
    remove()?;
    assert!(!path.exists());
    assert!(git.text(&["branch", "--list", "partial"])?.is_empty());
    Ok(())
}
