//! Reads a script's commands in order and keeps what says it waits: loops
//! and where they end, pauses, limits, and the check each run repeats.

use super::{MIN_PAUSE_MS, Poll, Target, words};

/// Words read from one script, and from each script a shell wrapper runs.
const MAX_WORDS: usize = 512;

/// Shells inside shells read; deeper scripts are not.
const MAX_DEPTH: u8 = 2;

/// Programs that only shape or test what a check printed, or set the loop
/// up, and so never say what it waits for.
const PLUMBING: &[&str] = &[
    ":", "awk", "break", "cat", "cd", "column", "continue", "cut", "date", "declare", "echo",
    "egrep", "esac", "exit", "export", "false", "fi", "grep", "head", "jq", "let", "local",
    "printf", "read", "return", "rg", "sed", "seq", "set", "sleep", "sort", "tail", "tee", "tr",
    "true", "uniq", "wc", "xargs",
];

/// Words that start a compound command or join one, before the command that
/// does the work.
const KEYWORDS: &[&str] = &[
    "!", "command", "do", "elif", "else", "exec", "if", "then", "time",
];

/// Shells whose `-c` script is read as part of the command.
const SHELLS: &[&str] = &["bash", "dash", "ksh", "sh", "zsh"];

/// `gh` options that take a value, which is never the PR or run number.
const GH_VALUES: &[&str] = &[
    "-R",
    "--repo",
    "-i",
    "--interval",
    "--json",
    "-q",
    "--jq",
    "-t",
    "--template",
    "-j",
    "--job",
    "-a",
    "--attempt",
];

/// What the command's parts have said so far.
#[derive(Debug, Default)]
pub(super) struct Scan {
    /// Loops open at this point: `for`, `while`, or `until` not yet `done`.
    open: u32,
    /// Between a loop's keyword and its `do`, where an unquoted `for` header
    /// counts, storing the double-quoted substitution depth at which the loop
    /// opened so a quoted `"$(seq …)"` does not count as multiple iterations.
    header: Option<u8>,
    /// A `sleep` ran inside the outermost loop open, or one that ended.
    slept: bool,
    /// A loop that slept has ended: what follows reads its result.
    polled: bool,
    /// What was named before the outermost loop began, and whether a watch
    /// had already started, kept for when it ends without waiting: such a
    /// loop only works, it does not wait.
    saved: Option<(Option<Target>, Option<String>, bool)>,
    /// Pauses outside any loop, before the one that waits.
    before_ms: u64,
    /// The first pause inside the loop, unless it is a variable's.
    every_ms: Option<u64>,
    /// How many times a counted loop runs.
    tries: Option<u64>,
    timeout_ms: Option<u64>,
    /// A command that itself waits, such as `gh run watch`.
    watches: bool,
    /// The most specific target named, and the first other check.
    target: Option<Target>,
    command: Option<String>,
}

impl Scan {
    /// Reads `script`, a shell wrapper's at `depth`.
    pub(super) fn read(&mut self, script: &str, depth: u8) {
        words::commands(script, MAX_WORDS, &mut |words, subst_depth| {
            self.part(words, depth, subst_depth)
        });
    }

    /// Returns `true` when `words` unwrapped a shell wrapper script so the
    /// caller does not re-read double-quoted `$(…)` substitutions from it.
    fn part(&mut self, words: &[&str], depth: u8, subst_depth: u8) -> bool {
        let mut words = self.strip_words(words, subst_depth);
        let Some(&first) = words.first() else {
            return false;
        };
        match first {
            "for" => {
                self.open_loop(subst_depth);
                // Its words are what it counts, which follow in their own parts.
                return false;
            }
            "while" | "until" => {
                self.open_loop(subst_depth);
                words = self.strip_words(&words[1..], subst_depth);
            }
            "done" => {
                self.close_loop();
                return false;
            }
            _ => {}
        }
        // A limit or a shell around the script: what it runs comes after.
        let mut part_timeout: Option<u64> = None;
        let (was_slept, was_watches, was_before_ms) = (self.slept, self.watches, self.before_ms);
        let mut unwrapped_shell = false;
        loop {
            if let Some((limit, rest)) = timeout_args(words) {
                // Only a top-level `timeout` can bound the whole wait; we apply
                // it after reading the wrapped command if that command waits.
                if self.open == 0
                    && !self.polled
                    && let Some(limit) = limit
                {
                    part_timeout = Some(part_timeout.map_or(limit, |prev| prev.min(limit)));
                }
                words = self.strip_words(rest, subst_depth);
                continue;
            }
            if let Some(script) = shell_script(words) {
                if depth < MAX_DEPTH {
                    self.read(script, depth + 1);
                }
                unwrapped_shell = true;
                break;
            }
            break;
        }
        if !unwrapped_shell {
            self.run_command(words, subst_depth);
        }
        if let Some(limit) = part_timeout {
            if (self.slept && !was_slept) || (self.watches && !was_watches) {
                let bound = was_before_ms.saturating_add(limit);
                self.timeout_ms = Some(self.timeout_ms.map_or(bound, |prev| prev.min(bound)));
            } else if self.before_ms > was_before_ms {
                let added = self.before_ms - was_before_ms;
                self.before_ms = was_before_ms.saturating_add(added.min(limit));
            }
        }
        unwrapped_shell
    }

    fn run_command(&mut self, words: &[&str], subst_depth: u8) {
        let in_header = self.header == Some(subst_depth);
        if let [range] = words
            && in_header
            && let Some((from, to)) = range.split_once("..")
            && let (Ok(from), Ok(to)) = (from.parse::<u64>(), to.parse::<u64>())
        {
            self.count(Some(from.abs_diff(to).saturating_add(1)));
            return;
        }
        let Some(&first) = words.first() else {
            return;
        };
        let name = program(first);
        match name {
            "sleep" => self.sleep(&words[1..]),
            "seq" if in_header => {
                let numbers: Vec<u64> = words[1..]
                    .iter()
                    .map_while(|word| word.parse().ok())
                    .collect();
                self.count(match numbers[..] {
                    [count] if count > 0 => Some(count),
                    [from, to] if to >= from => Some(to.saturating_sub(from).saturating_add(1)),
                    [from, step, to] if step > 0 && to >= from => {
                        Some((to.saturating_sub(from) / step).saturating_add(1))
                    }
                    _ => None,
                });
            }
            _ if PLUMBING.contains(&name) => {}
            "[" | "[[" | "test" => {
                if let Some(path) = words.windows(2).find_map(|pair| {
                    matches!(pair[0], "-e" | "-f" | "-d" | "-s").then_some(pair[1])
                }) {
                    self.name(Target::Path(path.to_owned()));
                }
            }
            "gh" => self.gh(&words[1..]),
            "curl" | "wget" | "http" | "xh" => {
                if let Some(address) = words[1..].iter().find_map(|word| address(word)) {
                    self.name(Target::Address(address));
                }
            }
            "nc" | "ncat" if words.contains(&"-z") => {
                let plain: Vec<&str> = words[1..]
                    .iter()
                    .filter(|word| !word.starts_with('-'))
                    .copied()
                    .collect();
                if let [host, port] = plain[..] {
                    self.name(Target::Address(format!("{host}:{port}")));
                }
            }
            "kubectl" if matches!(words.get(1..3), Some(["wait", _] | ["rollout", "status"])) => {
                self.watches = true;
                self.other(words);
            }
            _ if first.starts_with(|c: char| c.is_ascii_alphabetic() || c == '.' || c == '/') => {
                self.other(words);
            }
            _ => {}
        }
    }

    /// Strips shell keywords, `env`, and leading variable assignments, noting
    /// `do` so a loop's header ends even when `do` precedes a nested loop.
    fn strip_words<'a, 'b>(&mut self, mut words: &'b [&'a str], subst_depth: u8) -> &'b [&'a str] {
        while let Some((first, rest)) = words.split_first() {
            if *first == "do" {
                if self.header == Some(subst_depth) {
                    self.header = None;
                }
                words = rest;
                continue;
            }
            let assigns = first.split_once('=').is_some_and(|(name, _)| {
                !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            });
            if KEYWORDS.contains(first) || program(first) == "env" || assigns {
                words = rest;
            } else {
                break;
            }
        }
        words
    }

    fn open_loop(&mut self, subst_depth: u8) {
        if self.open == 0 && !self.polled {
            self.saved = Some((self.target.clone(), self.command.clone(), self.watches));
        }
        self.open = self.open.saturating_add(1);
        self.header = Some(subst_depth);
    }

    /// A `done`: once the outermost loop ends, it either waited, and what
    /// follows only reads its result, or it did not, and is forgotten.
    fn close_loop(&mut self) {
        self.open = self.open.saturating_sub(1);
        self.header = None;
        if self.open > 0 || self.polled {
            return;
        }
        let watched_here = self
            .saved
            .as_ref()
            .is_some_and(|(_, _, watched)| self.watches && !*watched);
        if self.slept || watched_here {
            self.polled = true;
            self.saved = None;
            if !self.slept {
                self.tries = None;
            }
        } else if let Some((target, command, _)) = self.saved.take() {
            self.target = target;
            self.command = command;
            self.tries = None;
        }
    }

    fn count(&mut self, tries: Option<u64>) {
        if self.open == 1 && !self.polled && self.tries.is_none() {
            self.tries = tries;
        }
    }

    fn sleep(&mut self, args: &[&str]) {
        if self.polled {
            return;
        }
        let pause = args
            .iter()
            .filter_map(|word| duration(word))
            .fold(0u64, u64::saturating_add);
        if self.open > 0 {
            self.slept = true;
            if pause > 0 {
                self.every_ms.get_or_insert(pause);
            }
        } else {
            self.before_ms = self.before_ms.saturating_add(pause);
        }
    }

    fn gh(&mut self, args: &[&str]) {
        match args {
            ["auth" | "config", ..] => {}
            ["pr", "checks", rest @ ..] => {
                if rest.contains(&"--watch") || rest.contains(&"-w") {
                    self.watch(rest);
                }
                let number = positional(rest).and_then(|word| word.parse().ok());
                self.name(Target::Checks(number));
            }
            ["run", verb @ ("watch" | "view" | "list"), rest @ ..] => {
                if *verb == "watch" {
                    self.watch(rest);
                }
                let run = (*verb != "list")
                    .then(|| positional(rest))
                    .flatten()
                    .filter(|run| !run.is_empty() && run.chars().all(|c| c.is_ascii_digit()));
                self.name(Target::Run(run.map(str::to_owned)));
            }
            ["pr", "view", rest @ ..] => {
                if let Some(number) = positional(rest).and_then(|word| word.parse().ok()) {
                    self.name(Target::Pull(number));
                }
            }
            _ => self.other(&[&["gh"][..], args].concat()),
        }
    }

    /// A `gh` command that waits on its own, checking at its `--interval`.
    fn watch(&mut self, args: &[&str]) {
        self.watches = true;
        if let Some(every) = flag(args, &["-i", "--interval"]).filter(|every| *every > 0) {
            self.every_ms.get_or_insert(every.saturating_mul(1000));
        }
    }

    /// Whether a part read now is a check: what runs before any loop or
    /// pause is work the wait follows, not what it waits for.
    fn checking(&self) -> bool {
        self.open > 0 || self.polled || self.watches || self.before_ms > 0
    }

    /// Keeps the first named target: a later one is usually a step of the
    /// same check.
    fn name(&mut self, target: Target) {
        if self.checking() {
            self.target.get_or_insert(target);
        }
    }

    /// Keeps the first check that names no target, in its own words.
    fn other(&mut self, words: &[&str]) {
        if self.checking() && self.command.is_none() {
            let words: Vec<&str> = words
                .iter()
                .take_while(|word| !word.starts_with(['>', '<']) && !word.contains('>'))
                .take(6)
                .copied()
                .collect();
            self.command = Some(words.join(" "));
        }
    }

    pub(super) fn finish(self) -> Option<Poll> {
        let waits = self.watches || self.slept || self.before_ms >= MIN_PAUSE_MS;
        if !waits {
            return None;
        }
        let natural_limit = if self.watches {
            None
        } else if self.slept {
            self.tries
                .zip(self.every_ms)
                .map(|(tries, every)| tries.saturating_mul(every).saturating_add(self.before_ms))
        } else {
            Some(self.before_ms)
        };
        let limit_ms = match (self.timeout_ms, natural_limit) {
            (Some(timeout), Some(natural)) => Some(timeout.min(natural)),
            (timeout, natural) => timeout.or(natural),
        };
        let target = self
            .target
            .or(self.command.map(Target::Command))
            .unwrap_or(Target::Pause);
        Some(Poll {
            target,
            every_ms: self.every_ms,
            limit_ms,
        })
    }
}

/// A program's name without the folder it was run from, as `/bin/zsh`.
fn program(word: &str) -> &str {
    word.rsplit('/').next().unwrap_or(word)
}

/// The first argument of a `gh` command that is not an option or an
/// option's value, without a leading `#`.
fn positional<'a>(args: &[&'a str]) -> Option<&'a str> {
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        if *arg == "--" {
            return args.next().map(|arg| arg.trim_start_matches('#'));
        }
        if GH_VALUES.contains(arg) {
            args.next();
        } else if !arg.starts_with('-') {
            return Some(arg.trim_start_matches('#'));
        }
    }
    None
}

/// If `words` invokes `timeout`, returns its positive limit (if any) and the
/// wrapped command words that follow it.
fn timeout_args<'a, 'b>(words: &'b [&'a str]) -> Option<(Option<u64>, &'b [&'a str])> {
    let (first, mut rest) = words.split_first()?;
    if program(first) != "timeout" {
        return None;
    }
    while let Some((arg, tail)) = rest.split_first() {
        if *arg == "--" {
            rest = tail;
            break;
        }
        if matches!(*arg, "-k" | "--kill-after" | "-s" | "--signal") {
            rest = tail.get(1..)?;
        } else if arg.starts_with('-') {
            rest = tail;
        } else {
            break;
        }
    }
    let (limit, rest) = rest.split_first()?;
    let ms = duration(limit)?;
    Some(((ms > 0).then_some(ms), rest))
}

/// If `words` invokes a shell with `-c` (or combined short flags such as
/// `-lc`, optionally preceded by flags like `-l` or `--login`), returns the
/// script argument.
fn shell_script<'a>(words: &[&'a str]) -> Option<&'a str> {
    let (shell, rest) = words.split_first()?;
    if !SHELLS.contains(&program(shell)) {
        return None;
    }
    let mut index = 0;
    while let Some(&arg) = rest.get(index) {
        if arg == "--login" {
            index += 1;
            continue;
        }
        if arg == "-o" {
            index += 2;
            continue;
        }
        if arg.starts_with('-')
            && !arg.starts_with("--")
            && arg.len() > 1
            && arg[1..].chars().all(|c| c.is_ascii_alphabetic())
        {
            if arg[1..].contains('c') {
                return rest.get(index + 1).copied();
            }
            index += 1;
            continue;
        }
        break;
    }
    None
}

/// A `sleep` or `timeout` length: seconds, or a number with s, m, h, or d.
pub(super) fn duration(word: &str) -> Option<u64> {
    let (number, unit) = match word.char_indices().last()? {
        (end, 's') => (&word[..end], 1.),
        (end, 'm') => (&word[..end], 60.),
        (end, 'h') => (&word[..end], 3600.),
        (end, 'd') => (&word[..end], 86_400.),
        _ => (word, 1.),
    };
    let seconds = number.parse::<f64>().ok().filter(|n| n.is_finite())? * unit;
    (seconds >= 0.).then(|| (seconds * 1000.).min(u64::MAX as f64) as u64)
}

/// The number given to any of `names`, as `--interval 10` or
/// `--interval=10`.
fn flag(words: &[&str], names: &[&str]) -> Option<u64> {
    words.iter().enumerate().find_map(|(index, word)| {
        if names.contains(word) {
            return words.get(index + 1)?.parse().ok();
        }
        let (name, value) = word.split_once('=')?;
        names.contains(&name).then(|| value.parse().ok()).flatten()
    })
}

/// The host and path a URL names, without its scheme, credentials, or query,
/// or a bare `host:port`.
fn address(word: &str) -> Option<String> {
    let rest = word
        .strip_prefix("https://")
        .or_else(|| word.strip_prefix("http://"));
    let bare = rest.is_none()
        && !word.starts_with('-')
        && (word.starts_with("localhost") || word.starts_with("127.0.0.1"));
    let rest = rest.or(bare.then_some(word))?;
    let rest = rest.split(['?', '#']).next().unwrap_or(rest);
    let authority_end = rest.find('/').unwrap_or(rest.len());
    let rest = match rest[..authority_end].rfind('@') {
        Some(at) => &rest[at + 1..],
        None => rest,
    };
    let rest = rest.trim_end_matches('/');
    (!rest.is_empty()).then(|| rest.to_owned())
}
