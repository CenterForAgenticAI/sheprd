use super::*;

struct Home(tempfile::TempDir);

impl Home {
    fn new() -> Self {
        Self(tempfile::tempdir().unwrap())
    }

    fn path(&self) -> PathBuf {
        plain(std::fs::canonicalize(self.0.path()).unwrap())
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.path().join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn repo(&self, path: &str) -> PathBuf {
        self.write(&format!("{path}/.git/HEAD"), "ref: refs/heads/main\n");
        self.write(&format!("{path}/.git/config"), "");
        std::fs::create_dir_all(self.path().join(path).join(".git/objects")).unwrap();
        std::fs::create_dir_all(self.path().join(path).join(".git/refs")).unwrap();
        self.path().join(path)
    }

    /// Each source's folders, as they are told.
    fn search(&self) -> Vec<Vec<PathBuf>> {
        self.search_guarding(&[])
    }

    fn search_guarding(&self, guarded: &'static [&'static str]) -> Vec<Vec<PathBuf>> {
        let places = Places {
            configured: |_| Vec::new(),
            guarded,
            histfile: None,
            home: self.path(),
            jumps: Vec::new,
        };
        let mut told = Vec::new();
        places.search(|found| {
            told.push(found.into_iter().map(|folder| folder.path).collect());
            true
        });
        told
    }
}

#[test]
fn agent_sessions_come_before_the_shells_history() {
    let home = Home::new();
    let (shop, api, tool) = (
        home.repo("code/shop"),
        home.repo("code/api"),
        home.repo("tool"),
    );
    home.write(
        ".claude/history.jsonl",
        &format!(
            "{{\"display\":\"x\",\"timestamp\":1000,\"project\":{shop:?}}}\nnot json\n\
             {{\"display\":\"x\",\"timestamp\":2000,\"project\":\"/gone\"}}\n"
        ),
    );
    home.write(
        ".codex/sessions/2026/12/30/rollout-1.jsonl",
        &format!("{{\"type\":\"session_meta\",\"payload\":{{\"cwd\":{api:?}}}}}\n"),
    );
    home.write(".zsh_history", ": 1:0;cd code/shop\n: 2:0;cd ~/tool\n");
    assert_eq!(home.search(), [vec![api, shop], vec![tool]]);
}

/// The login shell that names these can be slow, so the usual ones go first.
#[test]
fn agents_kept_elsewhere_are_read_after_the_usual_ones() {
    let home = Home::new();
    let (shop, api) = (home.repo("code/shop"), home.repo("code/api"));
    for (dir, project) in [(".claude", &shop), ("agents/claude", &api)] {
        home.write(
            &format!("{dir}/history.jsonl"),
            &format!("{{\"timestamp\":1,\"project\":{project:?}}}\n"),
        );
    }
    let places = Places {
        configured: |home| {
            sheprd_traces::configured_roots(home, home, |name| {
                (name == "CLAUDE_CONFIG_DIR").then(|| "agents/claude".into())
            })
        },
        guarded: &[],
        histfile: None,
        home: home.path(),
        jumps: Vec::new,
    };
    let mut told = Vec::new();
    places.search(|found| {
        told.push(
            found
                .into_iter()
                .map(|folder| folder.path)
                .collect::<Vec<_>>(),
        );
        true
    });
    assert_eq!(told, [vec![shop], vec![api]]);
}

/// An agent's own history may be kept behind a guarded folder too, by its
/// environment or a link.
#[cfg(unix)]
#[test]
fn agent_history_in_a_guarded_folder_is_not_read() {
    use std::os::unix::fs::symlink;
    let home = Home::new();
    let shop = home.repo("code/shop");
    home.write(
        "Documents/claude/history.jsonl",
        &format!("{{\"timestamp\":1,\"project\":{shop:?}}}\n"),
    );
    home.write(
        "Documents/codex/sessions/2026/12/31/a.jsonl",
        &format!("{{\"payload\":{{\"cwd\":{shop:?}}}}}\n"),
    );
    let documents = home.path().join("Documents");
    let set_up = [
        Root {
            agent: AgentKind::Claude,
            dir: documents.join("claude/projects"),
        },
        Root {
            agent: AgentKind::Codex,
            dir: documents.join("codex/sessions"),
        },
    ];
    symlink(documents.join("claude"), home.path().join(".claude")).unwrap();
    symlink(documents.join("codex"), home.path().join(".codex")).unwrap();
    let usual = sheprd_traces::default_roots(&home.path());
    let guarded = Guard::new(&home.path(), &["Documents"]);
    let open = Guard::new(&home.path(), &[]);
    for roots in [set_up.as_slice(), usual.as_slice()] {
        assert!(sessions(roots, &guarded).is_empty());
        assert_eq!(sessions(roots, &open), [shop.clone(), shop.clone()]);
    }
}

#[test]
fn a_bare_name_is_taken_only_when_one_folder_has_it() {
    let home = Home::new();
    let api = home.repo("code/api");
    home.repo("code/web");
    home.repo("work/web");
    home.write(".bash_history", "cd web\ncd api && make\nls\n");
    assert_eq!(home.search(), [vec![api]]);
}

#[test]
fn the_newest_line_of_history_wins() {
    let home = Home::new();
    let (old, new) = (home.repo("code/old"), home.repo("code/new"));
    home.write(
        ".local/share/fish/fish_history",
        "- cmd: cd ~/code/old\n  when: 1\n- cmd: cd ~/code/new\n  when: 2\n",
    );
    assert_eq!(home.search(), [vec![new, old]]);
}

#[test]
fn home_hidden_and_plain_folders_are_left_out() {
    let home = Home::new();
    home.repo(".");
    home.repo(".password-store");
    home.repo(".config/nvim");
    std::fs::create_dir_all(home.path().join("notes")).unwrap();
    home.write(
        ".zsh_history",
        "cd ~/.password-store\ncd ~/.config/nvim\ncd ~/notes\ncd /\n",
    );
    assert_eq!(home.search(), Vec::<Vec<PathBuf>>::new());
}

#[test]
fn a_worktree_stands_for_its_main_checkout() {
    let home = Home::new();
    let shop = home.repo("code/shop");
    let git = shop.join(".git/worktrees/fix");
    home.write("code/shop/.git/worktrees/fix/HEAD", "ref: refs/heads/fix\n");
    home.write("code/shop/.git/worktrees/fix/commondir", "../..\n");
    home.write(".trees/fix/.git", &format!("gitdir: {}\n", git.display()));
    let guard = Guard::new(&home.path(), &[]);
    let found = Folder::of(&home.path().join(".trees/fix"), &home.path(), &guard).unwrap();
    assert_eq!((found.path, found.branch.as_deref()), (shop, Some("main")));
}

#[test]
fn only_plain_folders_are_read_from_a_line() {
    for (line, dir) in [
        (": 1:0;cd 'my app'", Some(Dir::Relative("my app".into()))),
        ("cd my\\ app; ls", Some(Dir::Relative("my app".into()))),
        // Git Bash writes this on Windows, where it names no folder.
        (
            "cd /srv/x",
            cfg!(unix).then(|| Dir::Absolute("/srv/x".into())),
        ),
        ("cd ~/x/y", Some(Dir::Home("x/y".into()))),
        ("cd ..", None),
        ("cd -", None),
        ("cd ~", None),
        ("cd $HOME/x", None),
        ("cd 'open", None),
        ("export TOKEN=cd /x", None),
    ] {
        assert_eq!(changed_to(line), dir, "{line}");
    }
}

#[test]
fn a_listener_that_left_ends_the_search() {
    let home = Home::new();
    let shop = home.repo("code/shop");
    home.write(
        ".claude/history.jsonl",
        &format!("{{\"timestamp\":1,\"project\":{shop:?}}}\n"),
    );
    let places = Places {
        configured: |_| Vec::new(),
        guarded: &[],
        histfile: None,
        home: home.path(),
        jumps: || panic!("still searching"),
    };
    places.search(|_| false);
}

/// macOS asks the person before an app may look into these, so nothing may
/// lead there: not another spelling, a link, or a worktree's repository.
#[cfg(unix)]
#[test]
fn a_guarded_folder_is_not_entered_by_any_way_in() {
    use std::os::unix::fs::symlink;
    let home = Home::new();
    let at = |path: &str| home.path().join(path);
    let shop = home.repo("code/shop");
    let kept = home.repo("Documents/kept");
    // A folder that leads there, straight and through a relative link.
    symlink(at("Documents"), at("work")).unwrap();
    symlink("../work/kept", at("code/link")).unwrap();
    // A folder whose Git files are there: a link, and a worktree.
    std::fs::create_dir_all(at("code/linked-git")).unwrap();
    symlink(kept.join(".git"), at("code/linked-git/.git")).unwrap();
    let git = kept.join(".git/worktrees/fix");
    home.write(
        "Documents/kept/.git/worktrees/fix/HEAD",
        "ref: refs/heads/fix\n",
    );
    home.write("Documents/kept/.git/worktrees/fix/commondir", "../..\n");
    home.write("code/tree/.git", &format!("gitdir: {}\n", git.display()));
    // One going round in circles leads nowhere.
    symlink(at("code/round"), at("code/round")).unwrap();
    home.write(
        ".zsh_history",
        "cd ~/Documents/kept\ncd ~/documents/kept\ncd ~/work/kept\ncd ~/code/link\n\
         cd ~/code/linked-git\ncd ~/code/tree\ncd ~/code/../Documents/kept\n\
         cd ~/code/round\ncd kept\ncd ~/code/shop\n",
    );
    assert_eq!(home.search_guarding(&["Documents"]), [vec![shop.clone()]]);
    // Nothing else keeps them out.
    let open = home.search().concat();
    assert!(open.contains(&shop) && open.contains(&kept), "{open:?}");
}
