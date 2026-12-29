//! Finds in a shell command the checks it runs, and what may change code.
//!
//! A command counts as a check only when it surely ran and its status is the
//! line's, and as harmless only when it is known to be: any other one may
//! have changed the code an earlier check looked at.

use super::{
    Check, is_prose,
    shell::{self, Part, Then, Write},
    variables::Variables,
};

/// Words of the shell's own grammar, and its built-in commands, that a
/// command follows.
pub(super) const KEYWORDS: [&str; 12] = [
    "!", "{", "builtin", "command", "do", "elif", "else", "if", "then", "time", "until", "while",
];

/// One thing a command did, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Step {
    Check(Found),
    /// It changed code.
    Edit,
    /// A check ran within another command, such as a loop or a subshell. How
    /// it ended is not followed, but it may print how many tests passed.
    Hidden,
    /// What follows runs in this folder, when it says which.
    Move(Option<String>),
    /// It may have changed code.
    Unknown,
}

/// A check in a command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Found {
    pub(super) check: Check,
    /// Whether the command can only succeed when the check does: it surely
    /// ran, and no pipe, `;`, `&`, or `||` swallows its exit status.
    pub(super) decides: bool,
    /// Whether nothing runs after it, so the command's failure is its own.
    pub(super) last: bool,
    /// Whether it never prints how many tests passed, so that such a count
    /// beside it is of another check.
    pub(super) countless: bool,
    /// What it ran, to tell the same check run again from one of other code.
    pub(super) words: String,
}

/// What `script` does. `cut` is whether more of it follows, unseen.
pub(super) fn steps(script: &str, cut: bool) -> Vec<Step> {
    let inner = shell::wrapped(script);
    let script = inner.as_deref().unwrap_or(script);
    let parts = shell::split(script);
    let pipefail = parts.first().is_some_and(sets_pipefail);
    let variables = Variables::of(script, &parts);
    let mut steps = Vec::new();
    for (index, part) in parts.iter().enumerate() {
        let part = &variables.fill(part, index);
        for inner in &part.inner {
            steps.extend(changes(inner));
        }
        if part.unread {
            steps.push(Step::Unknown);
        }
        let words = words(part);
        let sure = part.then != Then::Or && (index == 0 || parts[index - 1].then != Then::Or);
        steps.extend(moves(&words, sure));
        if let Some(check) = classify(&words) {
            // After a `||` it may never have run.
            let ran = parts[..index].iter().all(|part| part.then != Then::Or);
            let decides = !cut
                && ran
                && parts[index..].iter().all(|part| match part.then {
                    Then::And | Then::End => true,
                    Then::Pipe => pipefail,
                    Then::Background | Then::Or | Then::Sequence => false,
                });
            steps.push(Step::Check(Found {
                check,
                decides,
                last: !cut && index + 1 == parts.len(),
                countless: countless(&words, check),
                words: words
                    .iter()
                    .map(|word| bare(word))
                    .collect::<Vec<_>>()
                    .join(" "),
            }));
            // Its output lands there once it looked at the code.
            steps.extend(
                part.writes
                    .iter()
                    .filter(|write| !is_report(write))
                    .filter_map(|write| written(&write.path)),
            );
            continue;
        }
        if !words.is_empty() {
            steps.extend(change(&words));
        }
        steps.extend(part.writes.iter().filter_map(|write| written(&write.path)));
    }
    if cut {
        steps.extend([Step::Move(None), Step::Unknown]);
    }
    steps
}

/// Where `words` moves the shell to; `sure` is whether they surely ran.
fn moves(words: &[&str], sure: bool) -> Option<Step> {
    let (first, rest) = words.split_first()?;
    if assigns(first) {
        return moves(rest, sure);
    }
    let folder = match *first {
        "builtin" | "command" | "time" => return moves(rest, sure),
        // It may be skipped, or run more than once.
        "!" | "do" | "elif" | "else" | "if" | "then" | "until" | "while" | "{" => {
            return moves(rest, false);
        }
        "cd" => match rest {
            [] => Some("~"),
            [folder] => Some(unquoted(folder)),
            _ => None,
        },
        "popd" | "pushd" => None,
        _ => return None,
    };
    let folder = folder
        .filter(|folder| sure && !folder.starts_with('-') && !folder.contains(['$', '(', '`']));
    Some(Step::Move(folder.map(str::to_owned)))
}

/// The words of `part`, a quoted one whole, with its quotes when they matter.
pub(super) fn words(part: &Part) -> Vec<&str> {
    let mut quote = None;
    let mut escaped = false;
    part.text
        .split(|c: char| {
            if escaped {
                escaped = false;
                return false;
            }
            match quote {
                Some(open) if c == open => quote = None,
                Some('"') | None if c == '\\' => escaped = true,
                Some(_) => {}
                None if matches!(c, '\'' | '"') => quote = Some(c),
                None => return c.is_whitespace(),
            }
            false
        })
        .filter(|word| !word.is_empty())
        .map(plain)
        .collect()
}

/// `word` without quotes around it that change nothing, as in `"--fix"`. They
/// stay on what may name a task, as `just commit "check"` runs no `check`.
fn plain(word: &str) -> &str {
    let inner = bare(word);
    if !inner.starts_with('-') && task(inner).is_some() {
        return word;
    }
    inner
}

/// `word` without quotes around it that the shell reads the same without.
fn bare(word: &str) -> &str {
    ['\'', '"']
        .into_iter()
        .find_map(|quote| word.strip_prefix(quote)?.strip_suffix(quote))
        .filter(|inner| {
            // Quoted, `A=1` is a command's name and gives nothing.
            !inner.is_empty()
                && !assigns(inner)
                && inner
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "%+,-./:=@_".contains(c))
        })
        .unwrap_or(word)
}

/// `set -o pipefail`, or flags that end in `o` such as `set -euo pipefail`.
fn sets_pipefail(part: &Part) -> bool {
    let words = words(part);
    words.first() == Some(&"set")
        && matches!(part.then, Then::And | Then::Sequence)
        && words
            .windows(2)
            .any(|pair| pair[0].starts_with('-') && pair[0].ends_with('o') && pair[1] == "pipefail")
}

/// What `part` changes, whatever it checks.
fn changes(part: &Part) -> Vec<Step> {
    let mut steps: Vec<_> = part.inner.iter().flat_map(changes).collect();
    if part.unread {
        steps.push(Step::Unknown);
    }
    let words = words(part);
    if !words.is_empty() {
        steps.extend(change_or_check(&words));
    }
    steps.extend(part.writes.iter().filter_map(|write| written(&write.path)));
    steps
}

/// The program a word names, without its folder.
fn program(word: &str) -> &str {
    let word = unquoted(word);
    word.rsplit('/').next().unwrap_or(word)
}

pub(super) fn unquoted(word: &str) -> &str {
    word.trim_matches(['\'', '"'])
}

/// `NAME=value` ahead of a command.
pub(super) fn assigns(word: &str) -> bool {
    word.split_once('=').is_some_and(|(name, _)| {
        !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    })
}

/// The command in `words`, past what only wraps it.
fn unwrapped<'a, 'w>(words: &'a [&'w str]) -> Option<&'a [&'w str]> {
    let (first, rest) = words.split_first()?;
    // An assignment ahead of the command, as in `RUST_LOG=debug cargo test`.
    if assigns(first) {
        return unwrapped(rest);
    }
    match program(first) {
        "time" | "nice" | "command" | "exec" | "npx" | "bunx" | "env" => unwrapped(rest),
        "timeout" | "gtimeout" => unwrapped(timed(rest)),
        // `sheprd chat rail run --name Tests -- cargo test`
        "sheprd" | "herdr-gpui" => {
            let at = rest.iter().position(|word| *word == "--")?;
            unwrapped(&rest[at + 1..])
        }
        _ => Some(words),
    }
}

/// Whether the `check` in `words` never prints a count of passed tests. A
/// repository's own task, whatever its name, may run some.
fn countless(words: &[&str], check: Check) -> bool {
    matches!(check, Check::Build | Check::Lint)
        && unwrapped(words)
            .and_then(<[_]>::first)
            .is_some_and(|first| {
                matches!(
                    program(first),
                    "cargo" | "eslint" | "oxlint" | "rustfmt" | "tsc" | "tsrs"
                )
            })
}

/// What `words` checks, looking through what only wraps the command.
fn classify(words: &[&str]) -> Option<Check> {
    let (first, rest) = unwrapped(words)?.split_first()?;
    let program = program(first);
    if rest.iter().any(|word| checks_nothing(unquoted(word))) {
        return None;
    }
    match program {
        "cargo" => {
            let rest = match rest.split_first() {
                Some((toolchain, rest)) if toolchain.starts_with('+') => rest,
                _ => rest,
            };
            match unquoted(rest.first()?) {
                "nextest" if rest.get(1) != Some(&"run") => None,
                // Compiles the tests without running them.
                "test" | "nextest" | "t" if rest.contains(&"--no-run") => Some(Check::Build),
                "test" | "nextest" | "t" => Some(Check::Tests),
                "clippy" => Some(Check::Lint),
                "fmt" => rest.contains(&"--check").then_some(Check::Lint),
                "build" | "check" | "b" | "c" => Some(Check::Build),
                _ => None,
            }
        }
        "just" | "make" | "npm" | "pnpm" | "yarn" | "bun" => {
            if rest.iter().any(|word| matches!(*word, "-n" | "--dry-run")) {
                return None;
            }
            let mut words = rest.iter().map(|word| unquoted(word));
            if words.any(|word| !word.starts_with('-') && rewrites(word)) {
                return None;
            }
            tasks(program, rest).into_iter().find_map(task)
        }
        "gradle" | "gradlew" => gradle(rest),
        "go" | "swift" | "deno" | "dotnet" | "mix" | "mvn" => {
            if rest.get(1) == Some(&"list") {
                return None;
            }
            match unquoted(rest.first()?) {
                // `go test -c` only compiles them.
                "test" if program == "go" && rest.contains(&"-c") => Some(Check::Build),
                "test" => Some(Check::Tests),
                "build" => Some(Check::Build),
                "vet" | "lint" => Some(Check::Lint),
                "check" => Some(Check::Checks),
                _ => None,
            }
        }
        "python" | "python3" | "uv" | "poetry" => {
            let rest = rest
                .strip_prefix(&["-m"])
                .or_else(|| rest.strip_prefix(&["run"]))?;
            classify(rest)
        }
        "pytest" | "unittest" | "vitest" | "jest" | "rspec" | "ctest" => Some(Check::Tests),
        "ruff" | "biome" if rest.first() == Some(&"format") => {
            rest.contains(&"--check").then_some(Check::Lint)
        }
        "rustfmt" => rest.contains(&"--check").then_some(Check::Lint),
        "eslint" | "ruff" | "biome" | "clippy-driver" | "swiftlint" | "shellcheck" => {
            Some(Check::Lint)
        }
        "oxlint" => {
            let other = rest.iter().any(|word| {
                let word = unquoted(word);
                word.starts_with("--fix")
                    || word.starts_with("--debug")
                    || matches!(word, "--lsp" | "--print-config" | "--rules" | "-V")
            });
            (!other).then_some(Check::Lint)
        }
        // They read their flags in any case.
        "tsc" | "tsrs" => {
            let any = |flags: &[&str]| {
                rest.iter().any(|word| {
                    flags
                        .iter()
                        .any(|flag| unquoted(word).eq_ignore_ascii_case(flag))
                })
            };
            let other = any(&["--clean", "--dry", "--listFilesOnly", "--showConfig", "-v"])
                // Elsewhere it is `--declaration`.
                || any(&["-b", "--build"]) && any(&["-d"]);
            (!other).then_some(Check::Build)
        }
        "mypy" | "pyright" => Some(Check::Build),
        _ => None,
    }
}

/// The words given to the task `runner` that may name a task: not the value of
/// a flag, nor what is surely a task's own argument.
fn tasks<'w>(runner: &str, words: &[&'w str]) -> Vec<&'w str> {
    let scripts = !matches!(runner, "just" | "make");
    let mut names: Vec<&str> = Vec::new();
    let mut run = false;
    let mut words = words.iter().copied();
    while let Some(word) = words.next() {
        // How many words after it are its own.
        let own = match (runner, unquoted(word)) {
            // What follows is the script's. Without one yet, and for the
            // others, it only ends the flags.
            (_, "--") if scripts && !names.is_empty() => break,
            ("just", "--set") => 2,
            ("just", "-d" | "-f" | "--justfile" | "--working-directory")
            | ("make", "-C" | "-I" | "-f" | "--directory" | "--file" | "--makefile")
            | ("npm", "-C" | "-w" | "--prefix" | "--workspace")
            | ("pnpm", "-C" | "-F" | "--dir" | "--filter" | "--filter-prod")
            | ("yarn", "--cwd")
            | ("bun", "-F" | "--cwd" | "--filter") => 1,
            ("yarn", "workspace") if names.is_empty() => 1,
            (_, flag) if flag.starts_with('-') => 0,
            // `make NAME=value`
            (_, word) if !scripts && assigns(word) => 0,
            // Any after it is a script of that name.
            (_, "run") if scripts && !run => {
                run = true;
                0
            }
            (_, name) => {
                // A quoted word after another is more often its argument, but
                // `make` takes none.
                if names.is_empty() || runner == "make" || !word.starts_with(['\'', '"']) {
                    names.push(name);
                }
                0
            }
        };
        for _ in 0..own {
            words.next();
        }
    }
    names
}

/// What Gradle checks, by the first task it is given. Only tasks known to run
/// a check count: many that open alike only compile (`testClasses`), only
/// print (`buildEnvironment`), or change code (`lintFix`).
fn gradle(words: &[&str]) -> Option<Check> {
    let mut tasks = Vec::new();
    let mut words = words.iter().map(|word| unquoted(word));
    while let Some(word) = words.next() {
        match word {
            // These print what would run, or the version, and run nothing.
            "-m" | "--dry-run" | "--test-dry-run" | "-v" => return None,
            // Their value is no task, least of all one left out by `-x`.
            "-I"
            | "-b"
            | "-c"
            | "-g"
            | "-p"
            | "-x"
            | "--build-file"
            | "--console"
            | "--exclude-task"
            | "--gradle-user-home"
            | "--include-build"
            | "--init-script"
            | "--max-workers"
            | "--priority"
            | "--project-cache-dir"
            | "--project-dir"
            | "--settings-file"
            | "--tests"
            | "--warning-mode" => {
                words.next();
            }
            flag if flag.starts_with('-') => {}
            // It names what it is of too: `:app:testDebugUnitTest`.
            task => tasks.push(task.rsplit(':').next().unwrap_or(task)),
        }
    }
    if tasks
        .iter()
        .any(|task| task.contains("Fix") || task.ends_with("Apply") || task.ends_with("Format"))
    {
        return None;
    }
    match *tasks.first()? {
        "test" => Some(Check::Tests),
        "build" | "classes" | "testClasses" => Some(Check::Build),
        "check" => Some(Check::Checks),
        "lint" => Some(Check::Lint),
        // Android names one for each variant.
        task if task.starts_with("test") && task.ends_with("UnitTest") => Some(Check::Tests),
        task if task.starts_with("connected") && task.ends_with("AndroidTest") => {
            Some(Check::Tests)
        }
        task => task
            .strip_prefix("lint")
            .is_some_and(|variant| variant.ends_with("Debug") || variant.ends_with("Release"))
            .then_some(Check::Lint),
    }
}

/// The command `timeout` runs: past its flags and how long it may take. One
/// with a flag that takes a value of its own is not looked through.
fn timed<'a, 'w>(words: &'a [&'w str]) -> &'a [&'w str] {
    let flags = words.iter().take_while(|word| word.starts_with('-'));
    let after = flags.count();
    let timed = words
        .get(after)
        .is_some_and(|word| word.starts_with(|c: char| c.is_ascii_digit()));
    words.get(after + 1..).filter(|_| timed).unwrap_or_default()
}

/// Whether a check given `flag` checks nothing, or changes what it checks.
fn checks_nothing(flag: &str) -> bool {
    let flag = flag.split_once('=').map_or(flag, |(name, _)| name);
    matches!(
        flag,
        "--apply"
            | "--co"
            | "--collect-only"
            | "--explain"
            | "--fix"
            | "--fix-dry-run"
            | "--help"
            | "--init"
            | "--list"
            | "--listTests"
            | "--list-tests"
            | "--show-config"
            | "--showConfig"
            | "--show-only"
            | "--unsafe-fixes"
            | "--update"
            | "--updateSnapshot"
            | "--version"
            | "--write"
            | "-N"
            | "-h"
            | "-help"
            | "-list"
            | "-u"
            | "-version"
    )
}

/// What a repository's own task checks, by its name.
fn task(name: &str) -> Option<Check> {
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

/// What a command that checks nothing may have changed.
fn change(words: &[&str]) -> Option<Step> {
    let (first, rest) = words.split_first()?;
    if assigns(first) {
        return change(rest);
    }
    let any = |flags: &[&str]| rest.iter().any(|word| flags.contains(word));
    let program = program(first);
    match program {
        // What only wraps a command, or a part of the shell's own grammar.
        "time" | "builtin" | "command" | "exec" | "npx" | "env" | "if" | "then" | "else"
        | "elif" | "do" | "while" | "until" | "!" | "{" => change_or_check(rest),
        "sheprd" | "herdr-gpui" => {
            let at = rest.iter().position(|word| *word == "--")?;
            change_or_check(&rest[at + 1..])
        }
        "timeout" | "gtimeout" => match timed(rest) {
            [] => Some(Step::Unknown),
            timed => change_or_check(timed),
        },
        "xargs" => change_or_check(rest),
        "()" | "}" | "fi" | "done" | "for" | ":" | "[" | "[[" | "basename" | "break" | "cat"
        | "cd" | "cmp" | "continue" | "cut" | "date" | "df" | "diff" | "dirname" | "du"
        | "echo" | "egrep" | "exit" | "export" | "false" | "file" | "grep" | "head"
        | "hostname" | "id" | "jq" | "kill" | "less" | "ls" | "lsof" | "md5" | "mkdir" | "nl"
        | "pgrep" | "pkill" | "popd" | "printf" | "ps" | "pushd" | "pwd" | "read" | "readlink"
        | "realpath" | "return" | "rg" | "seq" | "set" | "shasum" | "sleep" | "sort" | "stat"
        | "tail" | "test" | "tr" | "tree" | "true" | "type" | "uname" | "uniq" | "unset"
        | "uptime" | "wait" | "wc" | "which" | "whoami" => {
            // `sort -o file` writes one.
            (program == "sort" && rest.iter().any(|word| word.starts_with("-o")))
                .then_some(Step::Unknown)
        }
        "awk" => rest
            .iter()
            .any(|word| word.contains('>') || word.starts_with("-i"))
            .then_some(Step::Unknown),
        "find" => rest
            .iter()
            .any(|word| {
                *word == "-delete"
                    || ["-exec", "-fls", "-fprint", "-ok"]
                        .iter()
                        .any(|flag| word.starts_with(flag))
            })
            .then_some(Step::Unknown),
        "sed" | "perl" if in_place(rest) => Some(Step::Edit),
        "sed" => None,
        "patch" => Some(Step::Edit),
        "mktemp" => (!makes_scratch(words)).then_some(Step::Unknown),
        "tee" => rest
            .iter()
            .filter(|word| !word.starts_with('-'))
            .find_map(|path| written(path)),
        "cp" => rest.last().and_then(|path| written(path)).map(unsure),
        "mv" | "rm" | "touch" => rest
            .iter()
            .filter(|word| !word.starts_with('-'))
            .find_map(|path| written(path))
            .map(unsure),
        "curl" => rest
            .iter()
            .position(|word| word.starts_with("-o") || word.starts_with("-O"))
            .map(|at| rest.get(at + 1).copied().unwrap_or_default())
            .and_then(written)
            .or_else(|| any(&["--output", "--remote-name"]).then_some(Step::Unknown))
            .map(unsure),
        "gh" => any(&["checkout", "clone", "download", "sync"]).then_some(Step::Unknown),
        "git" => git(rest),
        "cargo" => {
            let reads = matches!(
                rest.first(),
                Some(&("audit" | "bench" | "deny" | "doc" | "fetch" | "metadata" | "tree"))
            );
            (!reads && !any(&["--help", "--list", "--version", "-V", "-h"]))
                .then_some(Step::Unknown)
        }
        _ => Some(Step::Unknown),
    }
}

/// Whether `words` only make a new file or folder where scratch ones go.
pub(super) fn makes_scratch(words: &[&str]) -> bool {
    let Some((&"mktemp", rest)) = words.split_first() else {
        return false;
    };
    let rest = match rest {
        ["-d" | "-q", rest @ ..] => rest,
        rest => rest,
    };
    match rest {
        [] => true,
        ["-t", name] => !name.contains(['/', '$', '`']),
        [path] => is_scratch(unquoted(path)),
        _ => false,
    }
}

fn unsure(_: Step) -> Step {
    Step::Unknown
}

/// What a wrapped command changes. A check changes nothing, but one that may
/// print how many tests passed is told of.
fn change_or_check(words: &[&str]) -> Option<Step> {
    match classify(words) {
        Some(check) => (!countless(words, check)).then_some(Step::Hidden),
        None => change(words),
    }
}

/// Whether `sed` or `perl` was told to edit its files.
fn in_place(flags: &[&str]) -> bool {
    flags.iter().any(|flag| {
        flag.starts_with("--in-place")
            || flag.strip_prefix('-').is_some_and(|letters| {
                // The letters before one that takes a value.
                let end = letters.find(['e', 'f', 'l']).unwrap_or(letters.len());
                !letters.starts_with('-') && letters[..end].contains('i')
            })
    })
}

fn git(words: &[&str]) -> Option<Step> {
    let mut rest = words.iter();
    let command = loop {
        match *rest.next()? {
            "-C" | "-c" => {
                rest.next();
            }
            flag if flag.starts_with('-') => {}
            command => break command,
        }
    };
    match command {
        "am" | "apply" => Some(Step::Edit),
        "add" | "blame" | "branch" | "cat-file" | "check-ignore" | "commit" | "commit-tree"
        | "config" | "describe" | "diff" | "diff-tree" | "fetch" | "for-each-ref" | "grep"
        | "hash-object" | "log" | "ls-files" | "ls-remote" | "ls-tree" | "merge-base"
        | "merge-tree" | "push" | "range-diff" | "reflog" | "remote" | "rev-list" | "rev-parse"
        | "shortlog" | "show" | "show-ref" | "status" | "tag" | "version" | "worktree" => None,
        "stash" if matches!(rest.next(), Some(&("list" | "show"))) => None,
        _ => Some(Step::Unknown),
    }
}

/// Whether a check's output is saved in a file of its own, named for it, as
/// in `cargo test > results.json`. Any other file may be code, which the
/// check did not see with its output in it.
fn is_report(write: &Write) -> bool {
    let name = program(&write.path).to_ascii_lowercase();
    let Some((stem, extension)) = name.rsplit_once('.') else {
        return false;
    };
    !write.appends
        && matches!(
            extension,
            "csv" | "html" | "json" | "out" | "sarif" | "tap" | "xml"
        )
        && stem.split(['-', '_', '.']).any(|word| {
            matches!(
                word,
                "coverage" | "out" | "output" | "report" | "reports" | "result" | "results"
            )
        })
}

/// Whether `path` is in a folder for scratch files.
fn is_scratch(path: &str) -> bool {
    !path.contains("..")
        && [
            "/dev/",
            "/tmp/",
            "/private/tmp/",
            "/var/folders/",
            "$TMPDIR/",
            "${TMPDIR}/",
        ]
        .iter()
        .any(|folder| path.starts_with(folder))
}

/// What writing to `path` changes: nothing for prose, logs, and scratch
/// files, and there is no saying where a variable points.
fn written(path: &str) -> Option<Step> {
    let path = unquoted(path);
    if is_scratch(path) || is_prose(path) || path.ends_with(".log") {
        return None;
    }
    Some(if path.contains('$') || path.is_empty() {
        Step::Unknown
    } else {
        Step::Edit
    })
}
