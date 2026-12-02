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
    /// Between a loop's keyword and its `do`, where a `for` counts.
    header: bool,
    /// A `sleep` ran inside the outermost loop open, or one that ended.
    slept: bool,
    /// A loop that slept has ended: what follows reads its result.
    polled: bool,
    /// What was named before the outermost loop began, kept for when it
    /// ends without a pause: such a loop only works, it does not wait.
    saved: Option<(Option<Target>, Option<String>)>,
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
        words::commands(script, MAX_WORDS, &mut |words| self.part(words, depth));
    }

    fn part(&mut self, words: &[&str], depth: u8) {
        let Some(&first) = words.first() else { return };
        match first {
            "for" | "while" | "until" => self.open_loop(),
            "do" => self.header = false,
            "done" => return self.close_loop(),
            _ => {}
        }
        if first == "for" {
            // Its words are what it counts, which follow in their own parts.
            return;
        }
        let mut words = strip(if matches!(first, "while" | "until") {
            &words[1..]
        } else {
            words
        });
        // A limit or a shell around the script: what it runs comes after.
        loop {
            match words {
                ["timeout", limit, rest @ ..] if duration(limit).is_some() => {
                    self.timeout_ms = self.timeout_ms.or(duration(limit));
                    words = strip(rest);
                }
                [shell, flag, script, ..]
                    if SHELLS.contains(&program(shell))
                        && flag.starts_with('-')
                        && flag.ends_with('c') =>
                {
                    if depth < MAX_DEPTH {
                        self.read(script, depth + 1);
                    }
                    return;
                }
                _ => break,
            }
        }
        if let [range] = words
            && self.header
            && let Some((from, to)) = range.split_once("..")
            && let (Ok(from), Ok(to)) = (from.parse::<u64>(), to.parse::<u64>())
        {
            self.count(Some(to.saturating_sub(from).saturating_add(1)));
            return;
        }
        let Some(&program) = words.first() else {
            return;
        };
        match program {
            "sleep" => self.sleep(&words[1..]),
            "seq" if self.header => {
                let numbers: Vec<u64> = words[1..]
                    .iter()
                    .map_while(|word| word.parse().ok())
                    .collect();
                self.count(match numbers[..] {
                    [count] => Some(count),
                    [from, to] => Some(to.saturating_sub(from).saturating_add(1)),
                    [from, step, to] if step > 0 => {
                        Some((to.saturating_sub(from) / step).saturating_add(1))
                    }
                    _ => None,
                });
            }
            _ if PLUMBING.contains(&program) => {}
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
            _ if program.starts_with(|c: char| c.is_ascii_alphabetic() || c == '.' || c == '/') => {
                self.other(words);
            }
            _ => {}
        }
    }

    fn open_loop(&mut self) {
        if self.open == 0 && !self.polled {
            self.saved = Some((self.target.clone(), self.command.clone()));
        }
        self.open = self.open.saturating_add(1);
        self.header = true;
    }

    /// A `done`: once the outermost loop ends, it either waited, and what
    /// follows only reads its result, or it did not, and is forgotten.
    fn close_loop(&mut self) {
        self.open = self.open.saturating_sub(1);
        self.header = false;
        if self.open > 0 || self.polled {
            return;
        }
        if self.slept {
            self.polled = true;
        } else if let Some((target, command)) = self.saved.take() {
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
                if rest.contains(&"--watch") {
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
                    .filter(|run| run.chars().all(|c| c.is_ascii_digit()));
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
        if let Some(every) = flag(args, &["-i", "--interval"]) {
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
        let limit_ms = self.timeout_ms.or(if self.slept {
            self.tries
                .zip(self.every_ms)
                .map(|(tries, every)| tries.saturating_mul(every).saturating_add(self.before_ms))
        } else if self.watches {
            None
        } else {
            Some(self.before_ms)
        });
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
        if GH_VALUES.contains(arg) {
            args.next();
        } else if !arg.starts_with('-') {
            return Some(arg.trim_start_matches('#'));
        }
    }
    None
}

/// `words` without what comes before the command that does the work: shell
/// keywords and variable assignments, which may follow `export`.
fn strip<'a, 'b>(mut words: &'b [&'a str]) -> &'b [&'a str] {
    while let Some((first, rest)) = words.split_first() {
        let assigns = first.split_once('=').is_some_and(|(name, _)| {
            !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        });
        if KEYWORDS.contains(first) || assigns || matches!(*first, "export" | "local") {
            words = rest;
        } else {
            break;
        }
    }
    words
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

/// The host and path a URL names, without its scheme or query, or a bare
/// `host:port`.
fn address(word: &str) -> Option<String> {
    let rest = word
        .strip_prefix("https://")
        .or_else(|| word.strip_prefix("http://"));
    let bare = rest.is_none()
        && !word.starts_with('-')
        && (word.starts_with("localhost") || word.starts_with("127.0.0.1"));
    let rest = rest.or(bare.then_some(word))?;
    let rest = rest.split(['?', '#']).next().unwrap_or(rest);
    let rest = rest.trim_end_matches('/');
    (!rest.is_empty()).then(|| rest.to_owned())
}
