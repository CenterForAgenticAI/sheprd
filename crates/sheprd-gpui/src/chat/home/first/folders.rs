//! Which folder a new chat starts in, from what this computer already says
//! about where its person works: their agents' own sessions, then `zoxide`,
//! then the shell's history. Each source is told as soon as it is read, best
//! first, so a later one only adds rows below.
//!
//! History files can hold secrets: only folder paths ever leave this module,
//! and nothing of a line that is not one is kept or logged.

use sheprd_memory::Checkout;
use std::{
    collections::HashSet,
    io::{Read, Seek, SeekFrom},
    path::{Component, Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

/// Folders listed at most.
pub(crate) const MAX: usize = 24;
/// How much of a history file's end is read.
const TAIL: u64 = 512 * 1024;
/// How much of a Codex session is read for its first line.
const HEAD: u64 = 256 * 1024;
/// Codex sessions opened at most, newest first.
const CODEX_SESSIONS: usize = 60;
/// Where people keep code, under their home folder.
const ROOTS: [&str; 11] = [
    "code",
    "Code", // i18n: data
    "src",
    "dev",
    "Developer", // i18n: data
    "projects",
    "Projects", // i18n: data
    "work",
    "repos",
    "git",
    "workspace",
];
/// macOS asks before an app may read these: they are never looked into
/// until their folder is picked by hand.
// i18n: data
const GUARDED: [&str; 4] = ["Desktop", "Documents", "Downloads", "Library"];

/// A Git repository to work in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Folder {
    pub(crate) path: PathBuf,
    pub(crate) branch: Option<String>,
}

impl Folder {
    pub(crate) fn name(&self) -> String {
        self.path.file_name().map_or_else(
            || self.path.to_string_lossy().into_owned(),
            |name| name.to_string_lossy().into_owned(),
        )
    }

    /// The repository `dir` is in, by its main checkout: a worktree an agent
    /// was given goes away, its repository stays. Reads files only, never
    /// starting Git. `None` for the home folder itself, whatever it holds,
    /// for hidden folders, and for temporary ones.
    pub(crate) fn of(dir: &Path, home: &Path) -> Option<Self> {
        if !dir.is_absolute() || !dir.is_dir() {
            return None;
        }
        let top = dir.ancestors().find(|dir| dir.join(".git").exists())?;
        let mut path = top.to_owned();
        let mut checkout = Checkout::read(top)?;
        if checkout.common_dir != checkout.git_dir
            && checkout
                .common_dir
                .file_name()
                .is_some_and(|name| name == ".git")
            && let Some(main) = checkout.common_dir.parent()
            && main.is_dir()
        {
            path = main.to_owned();
            checkout = Checkout::read(main)?;
        }
        (!home.starts_with(&path) && !hidden(&path, home) && !temporary(&path, home)).then(|| {
            Self {
                branch: checkout.branch(),
                path,
            }
        })
    }

    /// A folder picked by hand, in a repository or not.
    pub(crate) fn chosen(path: PathBuf) -> Self {
        Self {
            branch: Checkout::read(&path).and_then(|checkout| checkout.branch()),
            path,
        }
    }
}

fn hidden(path: &Path, home: &Path) -> bool {
    path.strip_prefix(home).unwrap_or(path).components().any(
        |part| matches!(part, Component::Normal(name) if name.to_string_lossy().starts_with('.')),
    )
}

fn temporary(path: &Path, home: &Path) -> bool {
    !path.starts_with(home)
        && [
            "/tmp",
            "/private/tmp",
            "/var/folders",
            "/private/var/folders",
        ]
        .iter()
        .any(|dir| path.starts_with(dir))
}

fn guarded(path: &Path, home: &Path) -> bool {
    cfg!(target_os = "macos") && GUARDED.iter().any(|name| path.starts_with(home.join(name)))
}

/// Where to look.
pub(crate) struct Places {
    pub(crate) home: PathBuf,
    /// The shell's own history file, when its environment names one.
    pub(crate) histfile: Option<PathBuf>,
    /// The folders `zoxide` ranks, best first.
    pub(crate) jumps: fn() -> Vec<PathBuf>,
}

impl Places {
    pub(crate) fn here() -> Option<Self> {
        Some(Self {
            histfile: std::env::var_os("HISTFILE").map(PathBuf::from),
            home: sheprd_client::local_path::home_dir()?,
            jumps: zoxide,
        })
    }

    /// Tells `found` each source's new folders. Blocking: run it off the UI
    /// thread. `found` answers whether anyone still listens.
    pub(crate) fn search(&self, mut found: impl FnMut(Vec<Folder>) -> bool) {
        let mut listed = Listed::default();
        if !listed.tell(self, self.sessions(), &mut found)
            || !listed.tell(self, (self.jumps)(), &mut found)
        {
            return;
        }
        let roots = listed.roots(&self.home);
        let dirs = self
            .history()
            .into_iter()
            .filter_map(|dir| dir.resolve(&self.home, &roots))
            .collect();
        listed.tell(self, dirs, &mut found);
    }

    /// Where Claude and Codex last worked, newest first.
    fn sessions(&self) -> Vec<PathBuf> {
        let mut dirs = claude(&self.home);
        dirs.extend(codex(&self.home));
        dirs.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
        dirs.into_iter().map(|(_, dir)| dir).collect()
    }

    /// The folders the shell's history changed to, newest first.
    fn history(&self) -> Vec<Dir> {
        let files = [
            self.histfile.clone(),
            Some(self.home.join(".zsh_history")),
            Some(self.home.join(".local/share/fish/fish_history")),
            Some(self.home.join(".bash_history")),
        ];
        let mut read = HashSet::new();
        files
            .into_iter()
            .flatten()
            .filter(|file| read.insert(file.clone()))
            .filter_map(|file| tail(&file))
            .flat_map(|text| {
                let mut dirs: Vec<Dir> = text.lines().filter_map(changed_to).collect();
                dirs.reverse();
                dirs
            })
            .collect()
    }
}

#[derive(Default)]
struct Listed {
    seen: HashSet<PathBuf>,
    folders: Vec<PathBuf>,
}

impl Listed {
    fn tell(
        &mut self,
        places: &Places,
        dirs: Vec<PathBuf>,
        found: &mut impl FnMut(Vec<Folder>) -> bool,
    ) -> bool {
        let mut fresh = Vec::new();
        for dir in dirs {
            if self.folders.len() >= MAX {
                break;
            }
            if guarded(&dir, &places.home) || !self.seen.insert(dir.clone()) {
                continue;
            }
            if let Some(folder) = Folder::of(&dir, &places.home)
                && !self.folders.contains(&folder.path)
            {
                self.folders.push(folder.path.clone());
                fresh.push(folder);
            }
        }
        fresh.is_empty() || found(fresh)
    }

    /// Where a bare name typed after `cd` may be: home, the usual code
    /// folders, and beside repositories already found.
    fn roots(&self, home: &Path) -> Vec<PathBuf> {
        let mut roots = vec![home.to_owned()];
        let usual = ROOTS.iter().map(|name| home.join(name));
        let beside = self
            .folders
            .iter()
            .filter_map(|folder| folder.parent().map(Path::to_owned));
        for root in usual.chain(beside) {
            if !roots.contains(&root) && !guarded(&root, home) {
                roots.push(root);
            }
        }
        roots
    }
}

/// A folder as a shell line named it.
#[derive(Debug, PartialEq, Eq)]
enum Dir {
    Absolute(PathBuf),
    Home(PathBuf),
    /// Beneath whatever folder the shell was in, which history does not say.
    Relative(PathBuf),
}

impl Dir {
    fn resolve(self, home: &Path, roots: &[PathBuf]) -> Option<PathBuf> {
        match self {
            Self::Absolute(path) => Some(path),
            Self::Home(path) => Some(home.join(path)),
            // Two folders of one name leave no way to tell which was meant.
            Self::Relative(path) => {
                let mut places = HashSet::new();
                for root in roots {
                    let dir = root.join(&path);
                    if !guarded(&dir, home) && dir.is_dir() {
                        // One folder under two spellings, as on a disk that
                        // ignores case, is still one.
                        places.insert(std::fs::canonicalize(&dir).unwrap_or(dir));
                    }
                }
                let mut places = places.into_iter();
                places.next().filter(|_| places.next().is_none())
            }
        }
    }
}

/// The folder a history line changes to, in zsh's, bash's or fish's format.
fn changed_to(line: &str) -> Option<Dir> {
    let line = line.trim();
    let line = line.strip_prefix("- cmd: ").unwrap_or(line);
    // zsh's extended format: `: 1700000000:0;cd code`.
    let line = match line.strip_prefix(": ") {
        Some(rest) => rest.split_once(';')?.1,
        None => line,
    };
    let rest = line.trim_start().strip_prefix("cd ")?.trim_start();
    let word = first_word(rest)?;
    if word.starts_with('-') || word.contains(['$', '*', '`', '?', '\0']) {
        return None;
    }
    if let Some(path) = word.strip_prefix("~/") {
        return (!path.is_empty()).then(|| Dir::Home(path.into()));
    }
    let path = PathBuf::from(&word);
    if path.is_absolute() {
        return Some(Dir::Absolute(path));
    }
    let plain = path
        .components()
        .all(|part| matches!(part, Component::Normal(_)));
    (plain && !word.is_empty() && !word.starts_with('~')).then_some(Dir::Relative(path))
}

/// The first word of a command's arguments, with its quotes undone.
fn first_word(text: &str) -> Option<String> {
    let mut word = String::new();
    let mut quote = None;
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(open), c) if c == open => quote = None,
            (None, '\'' | '"') => quote = Some(c),
            (None | Some('"'), '\\') => word.push(chars.next()?),
            (None, c) if c.is_whitespace() || matches!(c, ';' | '&' | '|') => break,
            (_, c) => word.push(c),
        }
    }
    quote.is_none().then_some(word)
}

/// The end of a file, from its first whole line.
fn tail(path: &Path) -> Option<String> {
    let mut file = std::fs::File::open(path).ok()?;
    let length = file.metadata().ok().filter(|meta| meta.is_file())?.len();
    let start = length.saturating_sub(TAIL);
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut bytes = Vec::new();
    file.take(TAIL).read_to_end(&mut bytes).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    Some(if start == 0 {
        text.into_owned()
    } else {
        text.split_once('\n')?.1.to_owned()
    })
}

/// The folders Claude Code was prompted in, with when, in milliseconds.
fn claude(home: &Path) -> Vec<(u64, PathBuf)> {
    #[derive(serde::Deserialize)]
    struct Line {
        project: PathBuf,
        timestamp: u64,
    }
    tail(&home.join(".claude/history.jsonl"))
        .unwrap_or_default()
        .lines()
        .filter_map(|line| serde_json::from_str::<Line>(line).ok())
        .map(|line| (line.timestamp, line.project))
        .collect()
}

/// The folders Codex's newest sessions ran in. They are kept by day, so the
/// newest are found without listing every one.
fn codex(home: &Path) -> Vec<(u64, PathBuf)> {
    fn newest(dir: &Path) -> Vec<PathBuf> {
        let mut entries: Vec<PathBuf> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .filter_map(|entry| Some(entry.ok()?.path()))
            .collect();
        entries.sort_unstable_by(|a, b| b.cmp(a));
        entries
    }
    let days = newest(&home.join(".codex/sessions"))
        .into_iter()
        .flat_map(|year| newest(&year))
        .flat_map(|month| newest(&month));
    days.flat_map(|day| newest(&day))
        .filter(|file| file.extension().is_some_and(|kind| kind == "jsonl"))
        .take(CODEX_SESSIONS)
        .filter_map(|file| {
            let changed = file.metadata().ok()?.modified().ok()?;
            Some((millis(changed), codex_folder(&file)?))
        })
        .collect()
}

fn codex_folder(file: &Path) -> Option<PathBuf> {
    #[derive(serde::Deserialize)]
    struct Line {
        payload: Meta,
    }
    #[derive(serde::Deserialize)]
    struct Meta {
        cwd: PathBuf,
    }
    let file = std::io::BufReader::new(std::fs::File::open(file).ok()?.take(HEAD));
    let mut lines = serde_json::Deserializer::from_reader(file).into_iter::<Line>();
    Some(lines.next()?.ok()?.payload.cwd)
}

fn millis(at: SystemTime) -> u64 {
    at.duration_since(UNIX_EPOCH).map_or(0, |since| {
        u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
    })
}

fn zoxide() -> Vec<PathBuf> {
    let mut command = sheprd_client::new_command("zoxide");
    command
        .args(["query", "--list"])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    if let Some(path) = crate::login_env::path() {
        command.env("PATH", path);
    }
    let Ok(output) = command.output() else {
        return Vec::new();
    };
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .take(MAX * 4)
        .map(PathBuf::from)
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
