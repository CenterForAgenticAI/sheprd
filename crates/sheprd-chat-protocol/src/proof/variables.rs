//! What a script's own variables hold, where its text alone makes that
//! certain: a literal given once, by a command that surely ran.
//!
//! A name is not followed when anything else in the script may give it a
//! value, wherever that stands, nor when it comes from outside the script.

use std::collections::{HashMap, HashSet};

use super::{
    command::{KEYWORDS, assigns, makes_scratch, unquoted, words},
    shell::{Part, Then},
};

/// Stands for the file or folder `mktemp` made, whose name is not known but
/// whose place is. No program this knows has that name, so running it is as
/// unknown as it was.
const SCRATCH: &str = "$TMPDIR/scratch";

/// The longest script whose variables are followed, and the longest value, in
/// bytes. A script is an agent's to write and is read while the app draws, so
/// what filling one in costs has to stay small whatever it says.
const MAX_SCRIPT: usize = 64 * 1024;
const MAX_VALUE: usize = 256;

/// Names a shell gives values itself, some for a command that does not say
/// so, as `read` alone fills `REPLY`.
const SHELL_OWN: [&str; 24] = [
    "COPROC",
    "DIRSTACK",
    "EPOCHREALTIME",
    "EPOCHSECONDS",
    "EUID",
    "FUNCNAME",
    "GROUPS",
    "HISTCMD",
    "LINENO",
    "MAPFILE",
    "MATCH",
    "OLDPWD",
    "OPTARG",
    "OPTIND",
    "PIPESTATUS",
    "PPID",
    "PWD",
    "RANDOM",
    "REPLY",
    "SECONDS",
    "SRANDOM",
    "UID",
    "reply",
    "status",
];

struct Variable {
    /// The command that gives it its value.
    at: usize,
    value: String,
}

/// The variables to follow, by name.
#[derive(Default)]
pub(super) struct Variables(HashMap<String, Variable>);

/// The top-level commands of `script`, `parts`, with the variables that are
/// certain filled in. A command one names may set another, as `$C` does after
/// `C=source`, so what they became is read once more before it is trusted.
/// Those given one of the others are marked as [`Part::unsure`].
pub(super) fn filled(script: &str, parts: Vec<Part>) -> Vec<Part> {
    let mut names = HashSet::new();
    for part in &parts {
        name_given(part, &mut names);
    }
    let mut parts = followed(script, parts);
    if !names.is_empty() {
        for part in &mut parts {
            mark_unsure(part, &names);
        }
    }
    parts
}

fn followed(script: &str, parts: Vec<Part>) -> Vec<Part> {
    let variables = Variables::of(script, &parts);
    if variables.0.is_empty() {
        return parts;
    }
    let filled: Vec<_> = parts
        .iter()
        .enumerate()
        .map(|(at, part)| variables.fill(part, at))
        .collect();
    if variables.hold_in(&filled) {
        filled
    } else {
        parts
    }
}

impl Variables {
    /// The certain ones of `script`, whose top-level commands are `parts`, as
    /// far as they can be told before any is filled in.
    fn of(script: &str, parts: &[Part]) -> Self {
        if script.len() > MAX_SCRIPT || parts.iter().any(evaluates) {
            return Self::default();
        }
        let mut touched = HashMap::new();
        for part in parts {
            touch(part, &mut touched);
        }
        let mut found = HashMap::new();
        // Whether the command before surely ran and succeeded.
        let mut succeeded = false;
        for (at, part) in parts.iter().enumerate() {
            // From here on a command may be skipped, or be in a function.
            if opens_block(part) {
                break;
            }
            let ran = match at.checked_sub(1).map(|before| parts[before].then) {
                None | Some(Then::Sequence) => true,
                Some(Then::And) => succeeded,
                Some(_) => false,
            };
            // In a pipe or the background it is given to another shell.
            let kept = matches!(part.then, Then::And | Then::End | Then::Sequence);
            let certain =
                given(part).filter(|(name, _)| ran && kept && touched.get(*name) == Some(&1));
            // A literal always can be given, but `mktemp` may fail.
            succeeded = certain.as_ref().is_some_and(|(_, value)| value != SCRATCH);
            if let Some((name, value)) = certain {
                found.insert(name.to_owned(), Variable { at, value });
            }
        }
        Self(found)
    }

    /// Whether nothing in `filled` may give one of these another value.
    fn hold_in(&self, filled: &[Part]) -> bool {
        if filled.iter().any(|part| evaluates(part) || hides(part)) {
            return false;
        }
        let mut touched = HashMap::new();
        for part in filled {
            touch(part, &mut touched);
        }
        self.0
            .keys()
            .all(|name| touched.get(name.as_str()) == Some(&1))
    }

    /// `part`, the `at`th, with the variables given before it filled in.
    fn fill(&self, part: &Part, at: usize) -> Part {
        let mut part = part.clone();
        self.fill_in(&mut part, at);
        part
    }

    fn fill_in(&self, part: &mut Part, at: usize) {
        part.text = self.filled(&part.text, at);
        for write in &mut part.writes {
            write.path = self.filled(&write.path, at);
        }
        for inner in &mut part.inner {
            self.fill_in(inner, at);
        }
    }

    fn filled(&self, text: &str, at: usize) -> String {
        let mut filled = String::with_capacity(text.len());
        let mut quote = None;
        let mut rest = text.chars();
        while let Some(c) = rest.next() {
            match c {
                '\\' if quote != Some('\'') => {
                    filled.push(c);
                    filled.extend(rest.next());
                    continue;
                }
                '$' if quote != Some('\'') => {
                    if let Some((value, after)) = self.value(rest.as_str(), at) {
                        filled.push_str(value);
                        rest = after.chars();
                        continue;
                    }
                }
                '\'' | '"' if quote.is_none() => quote = Some(c),
                _ if quote == Some(c) => quote = None,
                _ => {}
            }
            filled.push(c);
        }
        filled
    }

    /// What the name at the start of `text`, right after a `$`, holds, and
    /// what follows it.
    fn value<'a>(&self, text: &'a str, at: usize) -> Option<(&str, &'a str)> {
        let bare = text.strip_prefix('{');
        let name = bare.unwrap_or(text);
        let end = name
            .find(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .unwrap_or(name.len());
        let (name, after) = name.split_at(end);
        let after = if bare.is_some() {
            after.strip_prefix('}')?
        } else {
            // Some shells read more here as part of it, such as `$a[1]`.
            let ends = after
                .chars()
                .next()
                .is_none_or(|c| c.is_whitespace() || matches!(c, '"' | ',' | '-' | '.' | '/'));
            ends.then_some(after)?
        };
        let variable = self.0.get(name).filter(|variable| variable.at < at)?;
        // Should `mktemp` fail, what is written on to its name is the path.
        let more = after.trim_start_matches('"').chars().next();
        if variable.value == SCRATCH
            && more.is_some_and(|c| !c.is_whitespace() && !matches!(c, '/' | '.'))
        {
            return None;
        }
        Some((&variable.value, after))
    }
}

/// The name `part` gives a certain value, and that value, when it does
/// nothing else.
fn given(part: &Part) -> Option<(&str, String)> {
    let words = words(part);
    let [word] = words[..] else {
        return None;
    };
    let (name, value) = word.split_once('=').filter(|_| assigns(word))?;
    if part.unread
        || !part.writes.is_empty()
        || !name.starts_with(|c: char| c.is_ascii_alphabetic())
        || SHELL_OWN.contains(&name)
        || name.starts_with("BASH")
    {
        return None;
    }
    if let [inner] = &part.inner[..] {
        let made = matches!(value, "$()" | "\"()\"")
            && inner.inner.is_empty()
            && inner.writes.is_empty()
            && !inner.unread
            && makes_scratch(&self::words(inner));
        return made.then(|| (name, SCRATCH.to_owned()));
    }
    // Nothing in it that a shell reads as more than itself.
    let literal = unquoted(value);
    (part.inner.is_empty()
        && !literal.trim().is_empty()
        && literal.len() <= MAX_VALUE
        && literal
            .chars()
            .all(|c| c == ' ' || c.is_ascii_alphanumeric() || "%+,-./:@_".contains(c)))
    .then(|| (name, literal.to_owned()))
}

/// Adds to `names` those `part` gives a value that may be a flag or a task.
/// A path is neither, and what a command prints is as unknown as a variable
/// from outside the script.
fn name_given(part: &Part, names: &mut HashSet<String>) {
    for word in words(part) {
        let Some((name, value)) = unquoted(word).split_once('=') else {
            continue;
        };
        let name = name.strip_suffix('+').unwrap_or(name);
        let named = !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        let harmless = unquoted(value)
            .split_whitespace()
            .all(|word| word == "$()" || word.contains('/') && !word.starts_with('-'));
        if named && !harmless {
            names.insert(name.to_owned());
        }
    }
    for inner in &part.inner {
        name_given(inner, names);
    }
}

fn mark_unsure(part: &mut Part, names: &HashSet<String>) {
    part.unsure = uses(&part.text, names);
    for inner in &mut part.inner {
        mark_unsure(inner, names);
    }
}

/// Whether the shell fills one of `names` in where `text` has it.
fn uses(text: &str, names: &HashSet<String>) -> bool {
    let mut quote = None;
    let mut rest = text.chars();
    while let Some(c) = rest.next() {
        match c {
            '\\' if quote != Some('\'') => {
                rest.next();
            }
            '$' if quote != Some('\'') => {
                let name = rest.as_str().trim_start_matches(['{', '!', '#']);
                let end = name
                    .find(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                    .unwrap_or(name.len());
                if names.contains(&name[..end]) {
                    return true;
                }
            }
            '\'' | '"' if quote.is_none() => quote = Some(c),
            _ if quote == Some(c) => quote = None,
            _ => {}
        }
    }
    false
}

/// Counts in `touched` the words of `part` that may give each name a value:
/// `name=a`, `name+=a`, and any that is the name alone, as in `read name` or
/// `for name in`, a flag's own as in `printf -vname` included.
fn touch<'a>(part: &'a Part, touched: &mut HashMap<&'a str, usize>) {
    for word in words(part) {
        let word = unquoted(word);
        let word = word
            .strip_prefix("-v")
            .or_else(|| word.strip_prefix("-a"))
            .unwrap_or(word);
        let end = word
            .find(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .unwrap_or(word.len());
        let (name, after) = word.split_at(end);
        if !name.is_empty() && !after.starts_with([' ', '/', '.']) {
            *touched.entry(name).or_default() += 1;
        }
    }
    for inner in &part.inner {
        touch(inner, touched);
    }
}

/// Whether `part` may give any variable a value: it runs text this does not
/// read in the same shell, or names what it sets by what another one holds.
/// So does changing how the shell splits what a variable holds.
fn evaluates(part: &Part) -> bool {
    // `\eval` and `\.` only pass over an alias of that name.
    let words: Vec<_> = words(part)
        .into_iter()
        .map(|word| word.strip_prefix('\\').unwrap_or(word))
        .collect();
    let sets = words.iter().any(|word| {
        matches!(
            *word,
            "export" | "getopts" | "mapfile" | "read" | "readarray" | "readonly" | "unset"
        )
    });
    words.iter().enumerate().any(|(at, word)| match *word {
        "declare" | "eval" | "local" | "source" | "typeset" => true,
        // One for the end alone runs once all else has.
        "trap" => !matches!(words[at + 1..], [_, "0" | "EXIT"]),
        // `-raname` is `-r -a name`.
        word if sets && word.starts_with('-') => word
            .split_once('a')
            .is_some_and(|(_, name)| !name.is_empty()),
        // An argument is more often the folder.
        "." => at == 0 || KEYWORDS.contains(&words[at - 1]) || assigns(words[at - 1]),
        word if word.starts_with("IFS") => true,
        // `printf` only prints one that no `-v` comes before.
        word => {
            unquoted(word).starts_with('$') && (sets || at > 0 && words[at - 1] == "-v")
                || word.starts_with("-v") && word.contains('$')
        }
    }) || part.inner.iter().any(evaluates)
}

/// Whether the command `part` runs is one a variable or another command names,
/// and so may be `source`. A path is not: it runs a program of its own.
fn hides(part: &Part) -> bool {
    let words = words(part);
    words.iter().enumerate().any(|(at, word)| {
        let runs = at == 0
            || KEYWORDS.contains(&words[at - 1])
            || assigns(words[at - 1])
            // A pattern of `case`.
            || words[at - 1].ends_with(')');
        let path = word.find('/') < word.find(['$', '`']) && word.contains('/')
            || word.rfind('/') > word.rfind('}');
        runs && !assigns(word) && word.contains(['$', '`']) && !path
    }) || part.inner.iter().any(hides)
}

/// Whether what follows `part` may be in a block or a function's body.
fn opens_block(part: &Part) -> bool {
    let words = words(part);
    // `name()`, and not what is left of a subshell or `name=$(command)`.
    let function = words
        .first()
        .and_then(|word| word.strip_suffix("()"))
        .is_some_and(|name| !name.is_empty() && !name.contains(['$', '=']));
    function
        || words.iter().any(|word| {
            matches!(
                *word,
                "{" | "case"
                    | "do"
                    | "elif"
                    | "else"
                    | "for"
                    | "function"
                    | "if"
                    | "repeat"
                    | "select"
                    | "then"
                    | "until"
                    | "while"
            )
        })
}
