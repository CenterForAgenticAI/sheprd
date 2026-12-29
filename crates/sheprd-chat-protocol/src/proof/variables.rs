//! What a script's own variables hold, where its text alone makes that
//! certain: a literal given once, by a command that surely ran.
//!
//! A name is not followed when anything else in the script may give it a
//! value, wherever that stands, nor when it comes from outside the script.

use super::{
    command::{KEYWORDS, assigns, makes_scratch, unquoted, words},
    shell::{Part, Then},
};

/// Stands for the file or folder `mktemp` made, whose name is not known but
/// whose place is. No program this knows has that name, so running it is as
/// unknown as it was.
const SCRATCH: &str = "$TMPDIR/scratch";

struct Variable {
    /// The command that gives it its value.
    at: usize,
    name: String,
    value: String,
}

#[derive(Default)]
pub(super) struct Variables(Vec<Variable>);

impl Variables {
    /// The certain ones of a script's top-level `parts`.
    pub(super) fn of(parts: &[Part]) -> Self {
        if parts.iter().any(evaluates) {
            return Self::default();
        }
        let mut found: Vec<Variable> = Vec::new();
        for (at, part) in parts.iter().enumerate() {
            // From here on a command may be skipped, or be in a function.
            if opens_block(part) {
                break;
            }
            let ran = match at.checked_sub(1).map(|before| parts[before].then) {
                None | Some(Then::Sequence) => true,
                // An assignment before it always succeeds.
                Some(Then::And) => found.last().is_some_and(|last| last.at + 1 == at),
                Some(_) => false,
            };
            // In a pipe or the background it is given to another shell.
            let kept = matches!(part.then, Then::And | Then::End | Then::Sequence);
            if ran
                && kept
                && let Some((name, value)) = given(part)
                && parts.iter().map(|part| touches(part, name)).sum::<usize>() == 1
            {
                found.push(Variable {
                    at,
                    name: name.to_owned(),
                    value,
                });
            }
        }
        Self(found)
    }

    /// `part`, the `at`th, with the variables given before it filled in.
    pub(super) fn fill(&self, part: &Part, at: usize) -> Part {
        let mut part = part.clone();
        if self.0.iter().any(|variable| variable.at < at) {
            self.fill_in(&mut part, at);
        }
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
        let variable = self
            .0
            .iter()
            .find(|variable| variable.at < at && variable.name == name)?;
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
        && literal
            .chars()
            .all(|c| c == ' ' || c.is_ascii_alphanumeric() || "%+,-./:@_".contains(c)))
    .then(|| (name, literal.to_owned()))
}

/// How many words of `part` may give `name` a value: `name=a`, `name+=a`,
/// and any that is the name alone, as in `read name` or `for name in`.
fn touches(part: &Part, name: &str) -> usize {
    let own = words(part)
        .iter()
        .filter_map(|word| unquoted(word).strip_prefix(name))
        .filter(|after| {
            after
                .chars()
                .next()
                .is_none_or(|c| !c.is_ascii_alphanumeric() && !matches!(c, '_' | ' ' | '/' | '.'))
        })
        .count();
    own + part
        .inner
        .iter()
        .map(|inner| touches(inner, name))
        .sum::<usize>()
}

/// Whether `part` runs text this does not read in the same shell, or changes
/// how the shell splits what a variable holds.
fn evaluates(part: &Part) -> bool {
    let words = words(part);
    words.iter().enumerate().any(|(at, word)| match *word {
        "eval" | "source" => true,
        // An argument is more often the folder.
        "." => at == 0 || KEYWORDS.contains(&words[at - 1]) || assigns(words[at - 1]),
        word => word.starts_with("IFS"),
    }) || part.inner.iter().any(evaluates)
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
