//! What a task runner such as `just`, `make`, or `npm` was asked to check, by
//! the names of a repository's own tasks.
//!
//! A word is a task's name only when it is surely not the value of a flag. So
//! a flag not listed here, ahead of the task, leaves the command no check: it
//! may take the next word, or keep the task from running, as `make -t` does.

use super::{
    Check,
    command::{assigns, unquoted},
};

/// The flags of a runner that let its tasks run.
struct Flags {
    /// Letters that stand alone, and may be joined, as in `-ks`.
    letters: &'static str,
    /// Letters whose value may only be joined to them, as in `-j4`.
    joined: &'static str,
    /// Letters that take the rest of the word, or else the next one.
    valued: &'static str,
    words: &'static [&'static str],
    /// Ones that take the next word when they hold no `=`.
    valued_words: &'static [&'static str],
}

const MAKE: Flags = Flags {
    letters: "BLRSbdeikmprsw",
    joined: "Ojl",
    valued: "CEIWfo",
    words: &[
        "--always-make",
        "--check-symlink-times",
        "--debug",
        "--environment-overrides",
        "--ignore-errors",
        "--jobs",
        "--keep-going",
        "--load-average",
        "--max-load",
        "--no-builtin-rules",
        "--no-builtin-variables",
        "--no-keep-going",
        "--no-print-directory",
        "--output-sync",
        "--print-data-base",
        "--print-directory",
        "--quiet",
        "--silent",
        "--stop",
        "--trace",
        "--warn-undefined-variables",
    ],
    valued_words: &[
        "--assume-new",
        "--assume-old",
        "--directory",
        "--eval",
        "--file",
        "--include-dir",
        "--makefile",
        "--new-file",
        "--old-file",
        "--what-if",
    ],
};

const JUST: Flags = Flags {
    letters: "gqv",
    joined: "",
    valued: "EFdf",
    words: &[
        "--allow-missing",
        "--global-justfile",
        "--highlight",
        "--no-cache",
        "--no-deps",
        "--no-dotenv",
        "--no-highlight",
        "--quiet",
        "--time",
        "--timestamp",
        "--unstable",
        "--verbose",
        "--yes",
    ],
    valued_words: &[
        "--color",
        "--dotenv-filename",
        "--dotenv-path",
        "--jobs",
        "--justfile",
        "--shell",
        "--shell-arg",
        "--tempdir",
        "--working-directory",
    ],
};

const NPM: Flags = Flags {
    letters: "dqs",
    joined: "",
    valued: "Cw",
    words: &[
        "--foreground-scripts",
        "--if-present",
        "--ignore-scripts",
        "--include-workspace-root",
        "--quiet",
        "--silent",
        "--verbose",
        "--workspaces",
    ],
    valued_words: &["--loglevel", "--prefix", "--script-shell", "--workspace"],
};

const PNPM: Flags = Flags {
    letters: "rswy",
    joined: "",
    valued: "CF",
    words: &[
        "--aggregate-output",
        "--color",
        "--fail-if-no-match",
        "--if-present",
        "--no-bail",
        "--no-color",
        "--parallel",
        "--recursive",
        "--report-summary",
        "--reporter-hide-prefix",
        "--sequential",
        "--silent",
        "--stream",
        "--use-stderr",
        "--workspace-root",
        "--yes",
    ],
    valued_words: &[
        "--changed-files-ignore-pattern",
        "--dir",
        "--filter",
        "--filter-prod",
        "--loglevel",
        "--reporter",
        "--resume-from",
        "--test-pattern",
        "--workspace-concurrency",
    ],
};

const YARN: Flags = Flags {
    letters: "ARTipstv",
    joined: "",
    valued: "",
    words: &[
        "--all",
        "--interlaced",
        "--parallel",
        "--recursive",
        "--silent",
        "--top-level",
        "--topological",
        "--topological-dev",
        "--verbose",
    ],
    valued_words: &["--cwd", "--exclude", "--from", "--include", "--jobs"],
};

const BUN: Flags = Flags {
    letters: "b",
    joined: "",
    valued: "F",
    words: &["--bun", "--if-present", "--silent"],
    valued_words: &["--cwd", "--filter"],
};

impl Flags {
    /// How many words after `flag` are its own, or `None` when it is not
    /// known to let a task run.
    fn takes(&self, flag: &str) -> Option<usize> {
        if flag.starts_with("--") {
            let (name, joined) = flag
                .split_once('=')
                .map_or((flag, false), |(name, _)| (name, true));
            return if self.valued_words.contains(&name) {
                Some(usize::from(!joined))
            } else {
                self.words.contains(&name).then_some(0)
            };
        }
        let mut letters = flag.strip_prefix('-')?.chars();
        while let Some(letter) = letters.next() {
            if self.valued.contains(letter) {
                return Some(usize::from(letters.as_str().is_empty()));
            }
            if self.joined.contains(letter) {
                return Some(0);
            }
            if !self.letters.contains(letter) {
                return None;
            }
        }
        Some(0)
    }
}

/// What `runner`, given `words`, checks.
pub(super) fn checked(runner: &str, words: &[&str]) -> Option<Check> {
    let mut plain = words.iter().map(|word| unquoted(word));
    if plain
        .any(|word| matches!(word, "-n" | "--dry-run") || !word.starts_with('-') && rewrites(word))
    {
        return None;
    }
    match runner {
        "just" => recipes(words),
        "make" => targets(words),
        "npm" => script(&NPM, words),
        "pnpm" => script(&PNPM, words),
        "yarn" => script(&YARN, words),
        "bun" => script(&BUN, words),
        _ => None,
    }
}

/// `make` reads flags anywhere, and any other word is a target.
fn targets(words: &[&str]) -> Option<Check> {
    let mut check = None;
    let mut flags = true;
    let mut words = words.iter().map(|word| unquoted(word));
    while let Some(word) = words.next() {
        if flags && word == "--" {
            flags = false;
        } else if flags && word.starts_with('-') {
            for _ in 0..MAKE.takes(word)? {
                words.next();
            }
        } else if !assigns(word) {
            check = check.or_else(|| task(word));
        }
    }
    check
}

/// `just` reads flags up to the first recipe. What follows that is another
/// recipe, or the arguments of one, which a quoted word more often is.
fn recipes(words: &[&str]) -> Option<Check> {
    let mut words = words.iter().copied();
    let first = loop {
        let word = words.next()?;
        match unquoted(word) {
            "--" => {}
            "--set" => {
                words.nth(1);
            }
            flag if flag.starts_with('-') => {
                for _ in 0..JUST.takes(flag)? {
                    words.next();
                }
            }
            value if assigns(value) => {}
            recipe => break recipe,
        }
    };
    task(first).or_else(|| words.find_map(later))
}

/// The script a package manager runs. After `run` it is the next word alone,
/// and else maybe one of a tool's own tasks, as in `pnpm turbo run test`.
fn script(flags: &Flags, words: &[&str]) -> Option<Check> {
    let mut run = false;
    let mut words = words.iter().copied();
    let first = loop {
        match unquoted(words.next()?) {
            "--" => {}
            flag if flag.starts_with('-') => {
                for _ in 0..flags.takes(flag)? {
                    words.next();
                }
            }
            "run" | "run-script" if !run => run = true,
            // What these name is where it runs.
            "workspace" if !run => {
                words.next();
            }
            "foreach" | "recursive" | "workspaces" if !run => {}
            name => break name,
        }
    };
    if run {
        return task(first);
    }
    // These are a package manager's own, and what follows names packages.
    if matches!(
        first,
        "add"
            | "ci"
            | "create"
            | "i"
            | "info"
            | "init"
            | "install"
            | "link"
            | "publish"
            | "remove"
            | "rm"
            | "un"
            | "uninstall"
            | "unlink"
            | "up"
            | "upgrade"
            | "view"
            | "why"
    ) {
        return None;
    }
    task(first).or_else(|| words.take_while(|word| *word != "--").find_map(later))
}

/// What a word after the first task checks, if it may be a task as well.
fn later(word: &str) -> Option<Check> {
    if word.starts_with(['-', '\'', '"']) || assigns(word) {
        return None;
    }
    task(word)
}

/// What a repository's own task checks, by its name.
pub(super) fn task(name: &str) -> Option<Check> {
    let has = |word: &str| name.split([':', '-', '_', '.']).any(|part| part == word);
    if has("test") || has("tests") {
        return Some(Check::Tests);
    }
    if has("lint") || has("clippy") {
        return Some(Check::Lint);
    }
    if has("typecheck") || has("build") {
        return Some(Check::Build);
    }
    (has("ci") || has("check") || has("verify")).then_some(Check::Checks)
}

/// Whether a repository's own task changes code, by its name.
fn rewrites(name: &str) -> bool {
    let has = |word: &str| name.split([':', '-', '_', '.']).any(|part| part == word);
    has("bless")
        || has("fix")
        || has("generate")
        || has("update")
        || has("write")
        || ((has("fmt") || has("format")) && !has("check"))
}
