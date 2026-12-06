//! The Details provider runs on Moonframe's provider thread. Only the host
//! sets the local root. A mod can select a discovered repository or browse a
//! directory beneath that root.
use moonframe::{Data, Handle, Native};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, VecDeque},
    fs,
    path::{Component, Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

pub(super) type Scope = Arc<Mutex<Option<String>>>;

/// How often an unchanged folder is read again. The provider ticks more often
/// (its `provider.toml` interval) only to notice another focused worktree,
/// which nothing else tells it about: that is read at once.
const REFRESH: Duration = Duration::from_secs(5);

#[derive(Clone, Default)]
pub(super) struct Details {
    pub(super) scope: Scope,
    current: Option<String>,
    repository: String,
    directory: String,
    last: Option<Value>,
    read_at: Option<Instant>,
}

impl Native for Details {
    fn start(&mut self, host: &Handle) -> Result<(), String> {
        self.tick(host);
        Ok(())
    }

    fn tick(&mut self, host: &Handle) {
        let scope = self.scope.lock().ok().and_then(|scope| scope.clone());
        if self.due(scope, Instant::now()) {
            self.read(host);
        }
    }

    fn receive(&mut self, host: &Handle, _: &str, message: Data) {
        let Some(scope) = message.get("scope").and_then(Data::as_str) else {
            return;
        };
        if self.current.as_deref() != Some(scope) {
            return;
        }
        if let Some(path) = message
            .get("reveal")
            .and_then(Data::as_str)
            .filter(|path| path.len() <= 4096)
        {
            if let Some(path) = reveal_target(Path::new(scope), path) {
                reveal(&path);
            }
            return;
        }
        if let Some(repo) = message
            .get("repository")
            .and_then(Data::as_str)
            .filter(|s| s.len() <= 4096)
        {
            repo.clone_into(&mut self.repository);
        } else if let Some(dir) = message.get("directory").and_then(Data::as_str).filter(|s| {
            s.len() <= 4096
                && Path::new(s)
                    .components()
                    .all(|c| matches!(c, Component::Normal(_)))
        }) {
            dir.clone_into(&mut self.directory);
        } else {
            return;
        }
        self.read(host);
    }
}

impl Details {
    /// Whether to read the folder now: at once for another folder (whose
    /// browsing starts over), and otherwise every [`REFRESH`].
    fn due(&mut self, scope: Option<String>, now: Instant) -> bool {
        if scope != self.current {
            self.current = scope;
            self.repository.clear();
            self.directory.clear();
            return true;
        }
        self.read_at
            .is_none_or(|at| now.saturating_duration_since(at) >= REFRESH)
    }

    /// Reads the current folder, and publishes it if anything changed.
    fn read(&mut self, host: &Handle) {
        let mut value = self.current.as_deref().map_or(Value::Null, |root| {
            snapshot(root, &self.repository, &self.directory)
        });
        self.read_at = Some(Instant::now());
        super::budget::fit(&mut value);
        if self.last.as_ref() != Some(&value) {
            host.publish_json(&value);
            self.last = Some(value);
        }
    }
}

fn reveal_target(root: &Path, supplied: &str) -> Option<PathBuf> {
    let root = root.canonicalize().ok()?;
    let supplied = Path::new(supplied);
    let path = if supplied.is_absolute() {
        supplied.to_owned()
    } else {
        root.join(supplied)
    }
    .canonicalize()
    .ok()?;
    path.starts_with(&root).then_some(path)
}

fn reveal(path: &Path) {
    #[cfg(target_os = "macos")]
    let result = sheprd_client::new_command("open")
        .arg("-R")
        .arg(path)
        .spawn();
    #[cfg(target_os = "windows")]
    let result = sheprd_client::new_command("explorer.exe")
        .arg(format!("/select,{}", path.display()))
        .spawn();
    #[cfg(target_os = "linux")]
    let result = sheprd_client::new_command("xdg-open")
        .arg(if path.is_dir() {
            path
        } else {
            path.parent().unwrap_or(path)
        })
        .spawn();
    if let Err(error) = result {
        tracing::warn!(category = "details", %error, "could not reveal the Details path");
    }
}

fn git(root: &Path, args: &[&str], deadline: Instant) -> Option<String> {
    let bytes = sheprd_vcs::git::git_bytes(
        root.to_str()?,
        args,
        "read project details",
        deadline,
        &|| false,
        512 * 1024,
    )
    .ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn repositories(root: &Path, deadline: Instant) -> Vec<PathBuf> {
    if let Some(top) = git(root, &["rev-parse", "--show-toplevel"], deadline) {
        return vec![PathBuf::from(top.trim_end_matches(['\r', '\n']))];
    }
    let mut found = Vec::new();
    let mut queue = VecDeque::from([(root.to_owned(), 0)]);
    let mut budget = 3000usize;
    while let Some((path, depth)) = queue.pop_front() {
        if Instant::now() >= deadline || found.len() == 24 {
            break;
        }
        if path.join(".git").exists() {
            found.push(path);
        } else if depth < 5
            && let Ok(entries) = fs::read_dir(path)
        {
            for entry in entries.take(budget).flatten() {
                budget -= 1;
                let name = entry.file_name();
                let name = name.to_string_lossy();
                if !name.starts_with('.')
                    && !matches!(
                        name.as_ref(),
                        "target" | "node_modules" | "build" | "dist" | "DerivedData"
                    )
                    && entry.file_type().is_ok_and(|kind| kind.is_dir())
                {
                    queue.push_back((entry.path(), depth + 1));
                }
            }
        }
    }
    found.sort();
    found
}

fn checkout_counts(repo: &Path, deadline: Instant) -> HashMap<String, (String, String)> {
    let read = |args: &[&str]| git(repo, args, deadline);
    let diff = read(&[
        "diff",
        "--no-ext-diff",
        "--no-renames",
        "--numstat",
        "-z",
        "HEAD",
        "--",
    ])
    .or_else(|| {
        read(&[
            "diff",
            "--no-ext-diff",
            "--no-renames",
            "--numstat",
            "-z",
            "--cached",
            "--",
        ])
    })
    .unwrap_or_default();
    parse_counts(&diff)
}

fn parse_counts(diff: &str) -> HashMap<String, (String, String)> {
    diff.split_terminator('\0')
        .filter_map(|row| {
            let mut fields = row.splitn(3, '\t');
            // Some Git versions write CRLF warnings before the first record.
            let added = fields.next()?.rsplit('\n').next()?.trim();
            let removed = fields.next()?.trim();
            let valid = |count: &str| {
                count == "-" || count.bytes().all(|c| c.is_ascii_digit()) && !count.is_empty()
            };
            if !valid(added) || !valid(removed) {
                return None;
            }
            Some((
                fields.next()?.to_owned(),
                (added.to_owned(), removed.to_owned()),
            ))
        })
        .collect()
}

fn checkout_details(repo: &Path, deadline: Instant) -> Value {
    let read = |args: &[&str]| git(repo, args, deadline);
    let counts = checkout_counts(repo, deadline);
    let changes = read(&["status", "--porcelain=v1", "--no-renames", "-z"]).map(|status| {
        status.split_terminator('\0').take(200).filter_map(|row| {
            let path = row.get(3..)?;
            Some(json!({ "path": path, "status": row.get(..2)?.trim(), "counts": counts.get(path) }))
        }).collect::<Vec<_>>()
    });
    let log = read(&["log", "-60", "--format=%H%x1f%h%x1f%P%x1f%an%x1f%s%x1e"]).map(|log| {
        log.split('\x1e')
            .map(|record| record.trim_start_matches('\n'))
            .filter(|record| !record.is_empty())
            .filter_map(|record| {
                let mut fields = record.splitn(5, '\x1f');
                let sha = fields.next()?.trim();
                let short = fields.next()?.trim();
                let parents = fields.next()?.trim();
                let author = fields.next()?.trim();
                let subject = fields.next().unwrap_or("").trim_end();
                Some(json!({
                    "sha": sha,
                    "short": short,
                    "parents": parents.split_whitespace().collect::<Vec<_>>(),
                    "author": author,
                    "subject": subject,
                }))
            })
            .collect::<Vec<_>>()
    });
    let branch = read(&["symbolic-ref", "--quiet", "--short", "HEAD"])
        .or_else(|| read(&["rev-parse", "--short", "HEAD"]));
    json!({ "path": repo, "branch": branch.as_deref().map(str::trim_end), "changes": changes, "log": log })
}

fn files(
    root: &Path,
    directory: &str,
    repository: Option<&Path>,
    counts: &HashMap<String, (String, String)>,
) -> Option<Vec<Value>> {
    let root = root.canonicalize().ok()?;
    let dir = root.join(directory).canonicalize().ok()?;
    if !dir.starts_with(&root) {
        return None;
    }
    let repository = repository.and_then(|path| path.canonicalize().ok());
    let mut entries: Vec<_> = fs::read_dir(dir)
        .ok()?
        .take(256)
        .flatten()
        .filter_map(|entry| {
            let kind = entry.file_type().ok()?;
            let name = entry.file_name().into_string().ok()?;
            (name != ".git").then_some((!kind.is_dir(), name))
        })
        .collect();
    entries.sort();
    Some(
        entries
            .into_iter()
            .map(|(file, name)| {
                let relative = Path::new(directory).join(&name);
                let change = file
                    .then(|| {
                        let repository = repository.as_ref()?;
                        let path = root.join(&relative).canonicalize().ok()?;
                        let relative = path.strip_prefix(repository).ok()?;
                        counts.get(&relative.to_string_lossy().replace('\\', "/"))
                    })
                    .flatten();
                json!({
                    "name": name,
                    "dir": !file,
                    "relative": relative,
                    "added": change.map(|counts| counts.0.as_str()),
                    "removed": change.map(|counts| counts.1.as_str()),
                })
            })
            .collect(),
    )
}

fn snapshot(scope: &str, wanted: &str, directory: &str) -> Value {
    let root = Path::new(scope);
    let deadline = Instant::now() + Duration::from_secs(2);
    let repos = repositories(root, deadline);
    let selected = repos
        .iter()
        .find(|repo| repo.as_path() == Path::new(wanted))
        .or_else(|| repos.first());
    let git = selected.map(|repo| checkout_details(repo, deadline));
    let browsed = root.join(directory).canonicalize().ok();
    let files_repo = browsed.as_ref().and_then(|dir| {
        repos
            .iter()
            .filter(|repo| repo.canonicalize().is_ok_and(|repo| dir.starts_with(repo)))
            .max_by_key(|repo| repo.components().count())
    });
    let counts = files_repo
        .map(|repo| checkout_counts(repo, deadline))
        .unwrap_or_default();
    let files = files(root, directory, files_repo.map(PathBuf::as_path), &counts);
    json!({ "scope": scope, "repos": repos, "git": git, "files": files,
        "directory": directory, "parent": Path::new(directory).parent() })
}

#[cfg(test)]
mod tests;
