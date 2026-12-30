//! Splits a shell script into its commands, as far as telling what each one
//! runs needs: quotes, here-documents, redirections, and substitutions.
//! What it cannot follow it says it cannot, never that nothing is there.

use std::{iter::Peekable, str::Chars};

/// What stands between two commands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Then {
    And,
    Background,
    End,
    Or,
    Pipe,
    Sequence,
}

/// A file a command's output is redirected into.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Write {
    /// Added to what it holds, with `>>`.
    pub(super) appends: bool,
    /// Without its quotes; a `$` they keep from the shell is written `\$`.
    pub(super) path: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Part {
    /// The command, without its redirections and here-documents.
    pub(super) text: String,
    pub(super) then: Then,
    pub(super) writes: Vec<Write>,
    /// Commands in its substitutions and subshells.
    pub(super) inner: Vec<Part>,
    /// It runs something this does not read, such as a backtick command.
    pub(super) unread: bool,
    /// It is given a variable whose value the script gives, but not for
    /// certain: this may be a flag such as `--fix`.
    pub(super) unsure: bool,
}

impl Part {
    fn new() -> Self {
        Self {
            text: String::new(),
            then: Then::End,
            writes: Vec::new(),
            inner: Vec::new(),
            unread: false,
            unsure: false,
        }
    }

    fn is_blank(&self) -> bool {
        self.text.trim().is_empty()
            && self.writes.is_empty()
            && self.inner.is_empty()
            && !self.unread
    }
}

/// Subshells and substitutions read within each other.
const DEPTH: usize = 8;

pub(super) fn split(script: &str) -> Vec<Part> {
    Reader {
        chars: script.chars().peekable(),
        documents: Vec::new(),
    }
    .list(0)
}

/// The script in `sh -c 'script'`, the way Codex runs every command, or
/// `None` for any other command, one with arguments after it included.
pub(super) fn wrapped(command: &str) -> Option<String> {
    let mut chars = command.trim().chars().peekable();
    let shell = argument(&mut chars)?;
    if !matches!(
        shell.rsplit('/').next(),
        Some("bash" | "dash" | "sh" | "zsh")
    ) {
        return None;
    }
    let flags = argument(&mut chars)?;
    if !matches!(flags.as_str(), "-c" | "-lc") {
        return None;
    }
    let script = argument(&mut chars)?;
    chars.next().is_none().then_some(script)
}

/// The next argument as the program gets it, or `None` when there is none, a
/// quote in it never closes, or the shell would work part of it out first.
fn argument(chars: &mut Peekable<Chars<'_>>) -> Option<String> {
    while chars.next_if(|c| c.is_whitespace()).is_some() {}
    chars.peek()?;
    let mut word = String::new();
    while let Some(c) = chars.next_if(|c| !c.is_whitespace()) {
        match c {
            '\'' => loop {
                match chars.next()? {
                    '\'' => break,
                    c => word.push(c),
                }
            },
            '"' => loop {
                match chars.next()? {
                    '"' => break,
                    '$' | '`' => return None,
                    '\\' => match chars.next()? {
                        '\n' => {}
                        c @ ('"' | '$' | '\\' | '`') => word.push(c),
                        c => word.extend(['\\', c]),
                    },
                    c => word.push(c),
                }
            },
            '\\' => word.push(chars.next()?),
            '$' | '`' | ';' | '&' | '|' | '<' | '>' | '(' | ')' => return None,
            c => word.push(c),
        }
    }
    Some(word)
}

struct Reader<'a> {
    chars: Peekable<Chars<'a>>,
    /// Ends of the here-documents that start on the next line,
    /// and whether the shell expands them.
    documents: Vec<(String, bool)>,
}

impl Reader<'_> {
    /// The commands up to the end, or the `)` closing them when nested.
    fn list(&mut self, depth: usize) -> Vec<Part> {
        let mut parts: Vec<Part> = Vec::new();
        let mut part = Part::new();
        while let Some(c) = self.chars.next() {
            let then = match c {
                ')' if depth > 0 => break,
                '\\' => {
                    match self.chars.next() {
                        // A line carried on.
                        Some('\n') | None => {}
                        Some(next) => part.text.extend(['\\', next]),
                    }
                    continue;
                }
                '\'' => {
                    part.text.push(c);
                    for next in self.chars.by_ref() {
                        part.text.push(next);
                        if next == '\'' {
                            break;
                        }
                    }
                    continue;
                }
                '"' => {
                    self.quoted(&mut part, depth);
                    continue;
                }
                '`' => {
                    self.backticks(&mut part);
                    continue;
                }
                '(' => {
                    self.nested(&mut part, depth);
                    continue;
                }
                '#' if part.text.chars().last().is_none_or(char::is_whitespace) => {
                    while self.chars.next_if(|next| *next != '\n').is_some() {}
                    continue;
                }
                '>' => {
                    self.redirect(&mut part);
                    continue;
                }
                '<' if self.chars.next_if_eq(&'<').is_some() => {
                    if self.chars.next_if_eq(&'<').is_none() {
                        self.chars.next_if_eq(&'-');
                        while self.chars.next_if_eq(&' ').is_some() {}
                        let plain = matches!(self.chars.peek(), Some('\'' | '"' | '\\'));
                        let end = self.word(false);
                        let end = end.trim_start_matches('\\').to_owned();
                        self.documents.push((end, !plain));
                    }
                    continue;
                }
                '&' if self.chars.next_if_eq(&'&').is_some() => Then::And,
                // `&> file`, whose `>` comes next.
                '&' if self.chars.peek() == Some(&'>') => continue,
                '&' => Then::Background,
                '|' if self.chars.next_if_eq(&'|').is_some() => Then::Or,
                '|' => {
                    self.chars.next_if_eq(&'&');
                    Then::Pipe
                }
                ';' => Then::Sequence,
                '\n' => {
                    self.skip_documents(&mut part);
                    if part.is_blank() {
                        // Also the line break after a `&&` or a `|`.
                        part.text.clear();
                        continue;
                    }
                    Then::Sequence
                }
                _ => {
                    part.text.push(c);
                    continue;
                }
            };
            part.then = then;
            parts.push(std::mem::replace(&mut part, Part::new()));
        }
        if part.is_blank() {
            // Nothing follows a last `;`, but a last `&` still counts.
            if let Some(last) = parts.last_mut()
                && last.then == Then::Sequence
            {
                last.then = Then::End;
            }
        } else {
            parts.push(part);
        }
        parts
    }

    fn quoted(&mut self, part: &mut Part, depth: usize) {
        part.text.push('"');
        while let Some(c) = self.chars.next() {
            match c {
                '"' => break,
                '\\' => {
                    part.text.push(c);
                    part.text.extend(self.chars.next());
                }
                '`' => self.backticks(part),
                '$' if self.chars.next_if_eq(&'(').is_some() => self.nested(part, depth),
                _ => part.text.push(c),
            }
        }
        part.text.push('"');
    }

    fn backticks(&mut self, part: &mut Part) {
        part.unread = true;
        for next in self.chars.by_ref() {
            if next == '`' {
                break;
            }
        }
    }

    /// What follows a `(`.
    fn nested(&mut self, part: &mut Part, depth: usize) {
        if depth >= DEPTH {
            part.unread = true;
            // Unreadable from here on, so nothing after it is a command.
            while self.chars.next().is_some() {}
            return;
        }
        // Something stands there, so what comes before is not read alone.
        part.text.push_str("()");
        part.inner.extend(self.list(depth + 1));
    }

    /// What follows a `>`: a file, unless it copies another descriptor.
    fn redirect(&mut self, part: &mut Part) {
        // The descriptor in front, as in `2> file`.
        let bare = part.text.trim_end_matches(|c: char| c.is_ascii_digit());
        if bare.is_empty() || bare.ends_with(char::is_whitespace) {
            part.text.truncate(bare.len());
        }
        let appends = self.chars.next_if_eq(&'>').is_some();
        self.chars.next_if_eq(&'|');
        let copies = self.chars.next_if_eq(&'&').is_some();
        let path = self.word(true);
        if copies && path.chars().all(|c| c.is_ascii_digit() || c == '-') {
            return;
        }
        part.writes.push(Write { appends, path });
    }

    /// The next word, without its quotes. `marks` is whether to write a `$`
    /// in single quotes, which names no variable, as `\$`.
    fn word(&mut self, marks: bool) -> String {
        while self.chars.next_if(|c| matches!(c, ' ' | '\t')).is_some() {}
        let mut word = String::new();
        let mut quote = None;
        while let Some(&c) = self.chars.peek() {
            match quote {
                Some(open) if c == open => quote = None,
                Some('\'') if marks && c == '$' => word.push_str("\\$"),
                Some(_) => word.push(c),
                None if matches!(c, '\'' | '"') => quote = Some(c),
                None if c.is_whitespace()
                    || matches!(c, ';' | '&' | '|' | '<' | '>' | '(' | ')') =>
                {
                    break;
                }
                None => word.push(c),
            }
            self.chars.next();
        }
        word
    }

    /// Skips the bodies of the here-documents opened on the line before.
    fn skip_documents(&mut self, part: &mut Part) {
        for (end, expands) in std::mem::take(&mut self.documents) {
            loop {
                let mut line = String::new();
                let mut ended = true;
                for c in self.chars.by_ref() {
                    if c == '\n' {
                        ended = false;
                        break;
                    }
                    line.push(c);
                }
                if line.trim() == end || ended {
                    break;
                }
                part.unread |= expands && (line.contains("$(") || line.contains('`'));
            }
        }
    }
}
