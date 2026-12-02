//! A command that waits: a loop that sleeps between checks, a long pause
//! before one, or a command that watches until something ends, such as
//! `gh run watch`. Agents wait on CI this way for many minutes, and the
//! script they run says little at a glance, so this reads from its text what
//! it waits for, how often it checks, and for how long at most. It is a
//! guess from the words, never run, and bounded, as it is read every frame.

use crate::{i18n::fl, notifications::safe_text};

/// Bytes of a command read; a script longer than this is cut.
const MAX_COMMAND: usize = 4096;

/// Words of the command read, across all its parts.
const MAX_WORDS: usize = 512;

/// The shortest pause, outside a loop, that counts as waiting: a short one
/// only lets something settle.
const MIN_PAUSE_MS: u64 = 10_000;

/// Characters of a target the row names.
const MAX_TARGET: usize = 80;

/// Programs that only shape or test what a check printed, or set the loop
/// up, and so never say what it waits for.
const PLUMBING: &[&str] = &[
    ":", "awk", "break", "cat", "cd", "column", "continue", "cut", "date", "declare", "done",
    "echo", "egrep", "esac", "exit", "export", "false", "fi", "grep", "head", "jq", "let", "local",
    "printf", "read", "return", "rg", "sed", "seq", "set", "sleep", "sort", "tail", "tee", "tr",
    "true", "uniq", "wc", "xargs",
];

/// Words that start a compound command or join one, before the command that
/// does the work.
const KEYWORDS: &[&str] = &[
    "!", "command", "do", "elif", "else", "exec", "if", "then", "time",
];

/// What a waiting command waits for, as far as its text says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Poll {
    pub(super) target: Target,
    /// The pause between checks, for a loop.
    pub(super) every_ms: Option<u64>,
    /// The longest it can wait, when the command bounds it: a counted loop,
    /// a single pause, or a `timeout`.
    pub(super) limit_ms: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Target {
    /// A pull request's CI checks (`gh pr checks`).
    Checks(Option<u64>),
    /// A CI run (`gh run watch`, `gh run view`).
    Run(Option<String>),
    /// A pull request (`gh pr view`).
    Pull(u64),
    /// A server answering, by its address (`curl`, `nc -z`).
    Address(String),
    /// A file appearing (`test -f`).
    Path(String),
    /// Some other check, by its words.
    Command(String),
    /// Nothing but the pause.
    Pause,
}

impl Poll {
    /// What `command` waits for, or `None` if it does not look like it
    /// waits.
    pub(super) fn of(command: &str) -> Option<Self> {
        let command = cut(command.trim(), MAX_COMMAND);
        let mut scan = Scan::default();
        let mut words = 0;
        for part in command.split(is_separator) {
            let part: Vec<&str> = part
                .split(|c: char| c.is_whitespace() || matches!(c, '"' | '\''))
                .filter(|word| !word.is_empty())
                .take(MAX_WORDS.saturating_sub(words))
                .collect();
            words += part.len();
            scan.part(&part);
            if words >= MAX_WORDS {
                break;
            }
        }
        scan.finish()
    }

    /// What it waits for, in a few words, such as "Waiting for CI checks on
    /// #1827".
    pub(super) fn text(&self) -> String {
        match &self.target {
            Target::Checks(Some(number)) => fl!("chat-poll-checks", number = number.to_string()),
            Target::Checks(None) => fl!("chat-poll-checks-any"),
            Target::Run(Some(run)) => fl!("chat-poll-run", run = safe_text(run, MAX_TARGET)),
            Target::Run(None) => fl!("chat-poll-run-any"),
            Target::Pull(number) => fl!("chat-poll-pull", number = number.to_string()),
            Target::Address(address) => {
                fl!(
                    "chat-poll-address",
                    address = safe_text(address, MAX_TARGET)
                )
            }
            Target::Path(path) => fl!("chat-poll-path", path = safe_text(path, MAX_TARGET)),
            Target::Command(command) => {
                fl!(
                    "chat-poll-command",
                    command = safe_text(command, MAX_TARGET)
                )
            }
            Target::Pause => fl!("chat-poll-pause"),
        }
    }

    /// How often it checks, such as "every 1m", when it loops.
    pub(super) fn cadence(&self) -> Option<String> {
        self.every_ms
            .map(|every| fl!("chat-poll-every", interval = span(every)))
    }
}

/// A span of time as briefly as it reads: "30s", "5m", "1m 30s".
pub(super) fn span(ms: u64) -> String {
    let seconds = ms / 1000;
    match seconds {
        60..3600 if seconds.is_multiple_of(60) => fl!("chat-poll-minutes", minutes = seconds / 60),
        3600.. if seconds.is_multiple_of(3600) => fl!("chat-poll-hours", hours = seconds / 3600),
        _ => crate::chat::text::duration(ms),
    }
}

/// What the command's parts have said so far.
#[derive(Debug, Default)]
struct Scan {
    /// A `for`, `while`, or `until` has begun.
    looped: bool,
    /// Pauses before any loop.
    before_ms: u64,
    /// The first pause inside the loop, unless it is a variable's.
    every_ms: Option<u64>,
    /// A `sleep` ran inside the loop, of whatever length.
    slept: bool,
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
    fn part(&mut self, words: &[&str]) {
        let mut words = strip(words);
        // A limit or a shell around the script: what it runs comes after.
        loop {
            match words {
                ["timeout", limit, rest @ ..] if duration(limit).is_some() => {
                    self.timeout_ms = self.timeout_ms.or(duration(limit));
                    words = strip(rest);
                }
                ["bash" | "sh" | "zsh", "-c" | "-lc" | "-ec", rest @ ..] => words = strip(rest),
                _ => break,
            }
        }
        let Some(&first) = words.first() else { return };
        if first == "for" {
            self.looped = true;
            // `for i in {1..9}`, which the braces split from the rest.
            return;
        }
        if matches!(first, "while" | "until") {
            self.looped = true;
            words = strip(&words[1..]);
        }
        if let [range] = words
            && self.looped
            && self.tries.is_none()
            && let Some((from, to)) = range.split_once("..")
            && let (Ok(from), Ok(to)) = (from.parse::<u64>(), to.parse::<u64>())
        {
            self.tries = Some(to.saturating_sub(from).saturating_add(1));
            return;
        }
        let Some(&program) = words.first() else {
            return;
        };
        match program {
            "sleep" => {
                let pause = words[1..]
                    .iter()
                    .filter_map(|word| duration(word))
                    .fold(0u64, u64::saturating_add);
                if self.looped {
                    self.slept = true;
                    if pause > 0 {
                        self.every_ms.get_or_insert(pause);
                    }
                } else {
                    self.before_ms = self.before_ms.saturating_add(pause);
                }
            }
            "seq" if self.looped && self.tries.is_none() => {
                let numbers: Vec<u64> = words[1..]
                    .iter()
                    .map_while(|word| word.parse().ok())
                    .collect();
                self.tries = match numbers[..] {
                    [count] => Some(count),
                    [from, to] => Some(to.saturating_sub(from).saturating_add(1)),
                    [from, step, to] if step > 0 => {
                        Some(to.saturating_sub(from) / step).map(|n| n.saturating_add(1))
                    }
                    _ => None,
                };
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

    fn gh(&mut self, args: &[&str]) {
        let number = |rest: &[&str]| {
            rest.iter()
                .find(|word| !word.starts_with('-'))
                .and_then(|word| word.trim_start_matches('#').parse().ok())
        };
        match args {
            ["auth" | "config", ..] => {}
            ["pr", "checks", rest @ ..] => {
                if rest.contains(&"--watch") {
                    self.watches = true;
                    if let Some(every) = flag(rest, &["-i", "--interval"]) {
                        self.every_ms.get_or_insert(every.saturating_mul(1000));
                    }
                }
                self.name(Target::Checks(number(rest)));
            }
            ["run", verb @ ("watch" | "view" | "list"), rest @ ..] => {
                if *verb == "watch" {
                    self.watches = true;
                    if let Some(every) = flag(rest, &["-i", "--interval"]) {
                        self.every_ms.get_or_insert(every.saturating_mul(1000));
                    }
                }
                let run = (*verb != "list")
                    .then(|| rest.iter().find(|word| !word.starts_with('-')))
                    .flatten()
                    .filter(|run| run.chars().all(|c| c.is_ascii_digit()));
                self.name(Target::Run(run.map(|run| (*run).to_owned())));
            }
            ["pr", "view", rest @ ..] => {
                if let Some(number) = number(rest) {
                    self.name(Target::Pull(number));
                }
            }
            _ => self.other(&[&["gh"][..], args].concat()),
        }
    }

    /// Whether a part read now is a check: what runs before any loop or
    /// pause is work the wait follows, not what it waits for.
    fn checking(&self) -> bool {
        self.looped || self.watches || self.before_ms > 0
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

    fn finish(self) -> Option<Poll> {
        let waits = self.watches || self.looped && self.slept || self.before_ms >= MIN_PAUSE_MS;
        if !waits {
            return None;
        }
        let every_ms = self.every_ms;
        let limit_ms = self.timeout_ms.or(if self.looped {
            self.tries
                .zip(every_ms)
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
            every_ms,
            limit_ms,
        })
    }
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

/// Where a command ends and the next begins, including inside `$(…)` and
/// braces, so each check is read on its own.
fn is_separator(c: char) -> bool {
    matches!(c, ';' | '&' | '|' | '(' | ')' | '`' | '{' | '}' | '\n')
}

/// A `sleep` or `timeout` length: seconds, or a number with s, m, h, or d.
fn duration(word: &str) -> Option<u64> {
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

/// `text` cut to at most `max` bytes, at a character's edge.
fn cut(text: &str, max: usize) -> &str {
    if text.len() <= max {
        return text;
    }
    let end = (0..=max)
        .rev()
        .find(|end| text.is_char_boundary(*end))
        .unwrap_or(0);
    &text[..end]
}

#[cfg(test)]
mod tests;
