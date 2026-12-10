//! The GitHub repository `gh` means in a folder: the one its pull request
//! numbers belong to when a command names none.
//!
//! Read from the checkout's own Git files, with no process and nothing
//! sent, and only when a finished command needs it. Each folder is read
//! once a turn, as the agent may add a remote or pick another default.

use std::{
    collections::HashMap,
    fs::File,
    io::Read,
    path::{Path, PathBuf},
};

use sheprd_chat_protocol::PullRequest;
use sheprd_memory::Checkout;
use url::Url;

/// Folders remembered; past it they are read again.
const MAX_FOLDERS: usize = 64;
/// The most of a Git configuration read; a longer one names nothing.
const MAX_CONFIG: u64 = 256 * 1024;

#[derive(Debug, Default)]
pub(super) struct Repositories(HashMap<PathBuf, Option<String>>);

impl Repositories {
    pub(super) fn clear(&mut self) {
        self.0.clear();
    }

    /// The `OWNER/REPO` on github.com that `gh` picks in `folder`, when its
    /// checkout's configuration settles it.
    pub(super) fn of(&mut self, folder: &Path) -> Option<String> {
        if let Some(known) = self.0.get(folder) {
            return known.clone();
        }
        if self.0.len() >= MAX_FOLDERS {
            self.0.clear();
        }
        let repo = read(folder);
        self.0.insert(folder.to_owned(), repo.clone());
        repo
    }
}

fn read(folder: &Path) -> Option<String> {
    // The agent inherits these, and they point `gh` elsewhere.
    if ["GH_REPO", "GH_HOST", "GIT_DIR"]
        .iter()
        .any(|name| std::env::var_os(name).is_some())
        || !folder.is_absolute()
        || !folder.is_dir()
    {
        return None;
    }
    let folder = std::fs::canonicalize(folder).ok()?;
    let path = Checkout::read(&folder)?.common_dir.join("config");
    let mut config = String::new();
    File::open(path)
        .ok()?
        .take(MAX_CONFIG + 1)
        .read_to_string(&mut config)
        .ok()?;
    (config.len() as u64 <= MAX_CONFIG)
        .then(|| base(&config))
        .flatten()
}

#[derive(Default)]
struct Remote<'a> {
    name: &'a str,
    /// What `gh repo set-default` chose: `base`, or an `OWNER/REPO`.
    resolved: Option<&'a str>,
    url: Option<&'a str>,
}

/// The repository `gh` picks from `config` when it cannot ask: the default
/// chosen, else the remote named `upstream`, `github`, or `origin`, in that
/// order, else the only one. `None` when that is not on github.com, or the
/// file leaves part of the answer to another.
fn base(config: &str) -> Option<String> {
    let mut remotes: Vec<Remote<'_>> = Vec::new();
    let mut inside = false;
    for line in config.lines().map(str::trim) {
        if let Some(header) = line.strip_prefix('[') {
            let section = header.to_ascii_lowercase();
            if section.starts_with("include") || section.starts_with("url ") {
                return None;
            }
            inside = section.starts_with("remote ");
            if inside {
                let name = header.split('"').nth(1)?;
                if !remotes.iter().any(|remote| remote.name == name) {
                    remotes.push(Remote {
                        name,
                        ..Remote::default()
                    });
                }
                // A name seen again goes on where it was.
                let at = remotes.iter().position(|remote| remote.name == name)?;
                let remote = remotes.remove(at);
                remotes.push(remote);
            }
            continue;
        }
        let Some(remote) = remotes.last_mut().filter(|_| inside) else {
            continue;
        };
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim().trim_matches('"');
        match key.trim().to_ascii_lowercase().as_str() {
            // Git fetches from the first.
            "url" => remote.url = remote.url.or(Some(value)),
            "gh-resolved" => remote.resolved = Some(value),
            _ => {}
        }
    }
    let chosen = if let Some(remote) = remotes.iter().find(|remote| remote.resolved.is_some()) {
        if let Some(repo) = remote.resolved.filter(|resolved| *resolved != "base") {
            return valid(repo);
        }
        remote
    } else {
        ["upstream", "github", "origin"]
            .iter()
            .find_map(|name| remotes.iter().find(|remote| remote.name == *name))
            .or_else(|| remotes.first().filter(|_| remotes.len() == 1))?
    };
    github(chosen.url?)
}

/// The `OWNER/REPO` a remote's address names on github.com.
fn github(remote: &str) -> Option<String> {
    let path = match remote.strip_prefix("git@github.com:") {
        Some(path) => path.to_owned(),
        None => {
            let url = Url::parse(remote).ok()?;
            let host = url.host_str()?;
            let known = match url.scheme() {
                "https" | "http" | "git" => host == "github.com",
                "ssh" => matches!(host, "github.com" | "ssh.github.com"),
                _ => false,
            };
            known.then(|| url.path().to_owned())?
        }
    };
    let path = path.trim_matches('/');
    valid(path.strip_suffix(".git").unwrap_or(path))
}

fn valid(repo: &str) -> Option<String> {
    PullRequest::new(repo, 1, Vec::new()).map(|pull| pull.repo)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn remote(name: &str, url: &str) -> String {
        format!("[remote \"{name}\"]\n\turl = {url}\n\tfetch = +refs/heads/*:refs/x/*\n")
    }

    #[test]
    fn every_way_to_write_a_github_remote_names_its_repository() {
        for url in [
            "https://github.com/o/r.git",
            "https://github.com/o/r/",
            "https://user:secret@github.com/o/r",
            "git@github.com:o/r.git",
            "ssh://git@github.com/o/r.git",
            "ssh://git@ssh.github.com:443/o/r.git",
        ] {
            assert_eq!(github(url).as_deref(), Some("o/r"), "{url}");
        }
        for url in [
            "https://gitlab.com/o/r.git",
            "https://github.com.example.com/o/r",
            "git@github-work:o/r.git",
            "https://github.com/o/r/tree",
            "/srv/git/r.git",
            "",
        ] {
            assert_eq!(github(url), None, "{url}");
        }
    }

    #[test]
    fn the_remote_gh_would_pick_names_the_repository() {
        let origin = remote("origin", "git@github.com:me/r.git");
        let upstream = remote("upstream", "https://github.com/o/r");
        assert_eq!(base(&origin).as_deref(), Some("me/r"));
        assert_eq!(base(&format!("{origin}{upstream}")).as_deref(), Some("o/r"));
        // `gh repo set-default` settles it, for a remote or a repository.
        let chosen = format!("{upstream}{origin}\tgh-resolved = base\n");
        assert_eq!(base(&chosen).as_deref(), Some("me/r"));
        let parent = format!("{origin}\tgh-resolved = them/r\n");
        assert_eq!(base(&parent).as_deref(), Some("them/r"));
        let only = remote("fork", "https://github.com/o/r");
        assert_eq!(base(&only).as_deref(), Some("o/r"));
    }

    #[test]
    fn a_configuration_that_settles_nothing_names_nothing() {
        let origin = remote("origin", "https://github.com/o/r");
        for config in [
            String::new(),
            "[core]\n\turl = https://github.com/o/r\n".to_owned(),
            format!("{origin}[include]\n\tpath = more\n"),
            format!("{origin}[url \"https://mirror/\"]\n\tinsteadOf = https://github.com/\n"),
            // `gh` would pick `upstream`, whose host is not known.
            format!("{origin}{}", remote("upstream", "git@github-work:o/r.git")),
            remote("a", "https://github.com/o/a") + &remote("b", "https://github.com/o/b"),
        ] {
            assert_eq!(base(&config), None, "{config}");
        }
    }

    #[test]
    fn a_folder_is_read_once_until_cleared() {
        let dir = tempfile::tempdir().unwrap();
        let git = dir.path().join(".git");
        let inside = dir.path().join("src");
        std::fs::create_dir_all(&git).unwrap();
        std::fs::create_dir(&inside).unwrap();
        std::fs::write(git.join("config"), remote("origin", "git@github.com:o/r")).unwrap();
        let mut repositories = Repositories::default();
        assert_eq!(repositories.of(&inside).as_deref(), Some("o/r"));
        std::fs::write(git.join("config"), remote("origin", "git@github.com:o/new")).unwrap();
        assert_eq!(repositories.of(&inside).as_deref(), Some("o/r"));
        repositories.clear();
        assert_eq!(repositories.of(&inside).as_deref(), Some("o/new"));
        assert_eq!(repositories.of(&dir.path().join("gone")), None);
        assert_eq!(repositories.of(Path::new("src")), None);
    }
}
