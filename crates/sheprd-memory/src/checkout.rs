//! The checkout a directory is in, found once with one Git call, and its
//! branch read from `HEAD` whenever it is needed: a chat may outlive a
//! `git switch`, and reading a file costs far less than running Git again
//! for every prompt.
use crate::{Error, Result};
use std::{
    path::{Path, PathBuf},
    process::Stdio,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checkout {
    /// The repository's Git common directory, absolute and canonical, which
    /// every worktree of it shares and memory is keyed by.
    pub common_dir: PathBuf,
    /// This worktree's own Git directory, whose `HEAD` names its branch.
    pub git_dir: PathBuf,
}

impl Checkout {
    /// The checkout `dir` is in.
    pub fn find(dir: &Path) -> Result<Self> {
        let output = match sheprd_client::new_command("git")
            .arg("-C")
            .arg(dir)
            .args(["rev-parse", "--absolute-git-dir", "--git-common-dir"])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
        {
            Ok(output) => output,
            Err(source) if source.kind() == std::io::ErrorKind::NotFound => {
                return Self::read(dir).ok_or(Error::NotInCheckout);
            }
            Err(source) => {
                return Err(Error::Git {
                    dir: dir.to_owned(),
                    source,
                });
            }
        };
        if !output.status.success() {
            return Err(Error::NotInCheckout);
        }
        let text = String::from_utf8(output.stdout).map_err(|_| Error::NotInCheckout)?;
        let mut lines = text.lines();
        let (Some(git_dir), Some(common)) = (lines.next(), lines.next()) else {
            return Err(Error::NotInCheckout);
        };
        // Git may print the common directory relative to `dir`.
        let common_dir = std::fs::canonicalize(dir.join(common)).map_err(|source| Error::Git {
            dir: dir.to_owned(),
            source,
        })?;
        Ok(Self {
            common_dir,
            git_dir: PathBuf::from(git_dir),
        })
    }

    /// The checkout `dir` is in, read from its files alone, with no Git
    /// process: what a caller that must not wait uses.
    pub fn read(dir: &Path) -> Option<Self> {
        Self::read_within(dir, |_| true)
    }

    /// [`Self::read`] that asks `allowed` about each path before it looks
    /// there, and finds nothing once one is refused: a `.git` file or link
    /// can lead anywhere.
    pub fn read_within(dir: &Path, allowed: impl Fn(&Path) -> bool) -> Option<Self> {
        find_from_fs(dir, allowed)
    }

    /// The branch checked out now, `None` when `HEAD` is detached or
    /// unreadable.
    pub fn branch(&self) -> Option<String> {
        let head = std::fs::read_to_string(self.git_dir.join("HEAD")).ok()?;
        branch_of(&head)
    }

    /// Local branch names currently present under `refs/heads`.
    pub fn local_branches(&self) -> Result<Vec<String>> {
        let output = match sheprd_client::new_command("git")
            .arg("--git-dir")
            .arg(&self.common_dir)
            .args(["for-each-ref", "--format=%(refname:strip=2)", "refs/heads"])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
        {
            Ok(output) => output,
            Err(source) if source.kind() == std::io::ErrorKind::NotFound => {
                return Ok(refs_heads_from_fs(&self.common_dir));
            }
            Err(source) => {
                return Err(Error::Git {
                    dir: self.common_dir.clone(),
                    source,
                });
            }
        };
        if !output.status.success() {
            return Ok(Vec::new());
        }
        let text = String::from_utf8(output.stdout).unwrap_or_default();
        Ok(text
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(str::to_owned)
            .collect())
    }
}

/// Pure-filesystem `.git` discovery, for [`Checkout::read`] and when `git`
/// is unavailable or sealed (demo mode).
fn find_from_fs(start: &Path, allowed: impl Fn(&Path) -> bool) -> Option<Checkout> {
    let mut dir = start;
    loop {
        let dot_git = dir.join(".git");
        if !allowed(&dot_git) {
            return None;
        }
        if dot_git.is_dir() {
            let common_dir = std::fs::canonicalize(&dot_git).ok()?;
            return Some(Checkout {
                git_dir: common_dir.clone(),
                common_dir,
            });
        }
        if dot_git.is_file() {
            let text = std::fs::read_to_string(&dot_git).ok()?;
            let raw = text.trim().strip_prefix("gitdir:")?.trim();
            let git_dir = if Path::new(raw).is_absolute() {
                PathBuf::from(raw)
            } else {
                dir.join(raw)
            };
            if !allowed(&git_dir) {
                return None;
            }
            let git_dir = std::fs::canonicalize(&git_dir).unwrap_or(git_dir);
            let common = std::fs::read_to_string(git_dir.join("commondir"))
                .ok()
                .map(|c| {
                    let p = Path::new(c.trim());
                    if p.is_absolute() {
                        p.to_path_buf()
                    } else {
                        git_dir.join(p)
                    }
                })
                .unwrap_or_else(|| git_dir.clone());
            if !allowed(&common) {
                return None;
            }
            let common_dir = std::fs::canonicalize(&common).unwrap_or(common);
            return Some(Checkout {
                common_dir,
                git_dir,
            });
        }
        dir = dir.parent()?;
    }
}

fn refs_heads_from_fs(common_dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let root = common_dir.join("refs").join("heads");
    collect_refs(&root, "", &mut out);
    out.sort();
    out
}

fn collect_refs(dir: &Path, prefix: &str, out: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        let full = if prefix.is_empty() {
            name
        } else {
            format!("{prefix}/{name}")
        };
        let path = entry.path();
        if path.is_dir() {
            collect_refs(&path, &full, out);
        } else if path.is_file() {
            out.push(full);
        }
    }
}

/// The branch a `HEAD` file names.
pub(crate) fn branch_of(head: &str) -> Option<String> {
    head.trim_end()
        .strip_prefix("ref: refs/heads/")
        .filter(|branch| !branch.is_empty())
        .map(str::to_owned)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn filesystem_fallback_finds_git_dir_and_branches() {
        let dir = tempfile::tempdir().unwrap();
        let dot_git = dir.path().join(".git");
        let heads = dot_git.join("refs").join("heads");
        std::fs::create_dir_all(heads.join("feat")).unwrap();
        std::fs::write(dot_git.join("HEAD"), "ref: refs/heads/feat/demo\n").unwrap();
        std::fs::write(
            heads.join("main"),
            "0123456789abcdef0123456789abcdef01234567\n",
        )
        .unwrap();
        std::fs::write(
            heads.join("feat").join("demo"),
            "0123456789abcdef0123456789abcdef01234567\n",
        )
        .unwrap();
        let found = Checkout::read(dir.path()).unwrap();
        assert_eq!(found.branch().as_deref(), Some("feat/demo"));
        assert_eq!(
            refs_heads_from_fs(&found.common_dir),
            vec!["feat/demo".to_owned(), "main".to_owned()]
        );
    }
}
