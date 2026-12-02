//! A shell script's simple commands, each as its words, the way a shell
//! would split them: quotes and backslashes keep separators and spaces
//! inside one word, `${…}` stays whole, comments and here-document bodies
//! are skipped, and a redirection such as `2>&1` does not end a command.
//! Only what is read is bounded; nothing is run.

/// Maximum nesting of double-quoted `$(…)` command substitutions read.
const MAX_SUBST_DEPTH: u8 = 4;

/// Reads `script`, handing each simple command's words and its double-quoted
/// `$(…)` substitution nesting depth (`0` for top-level/unquoted commands) to
/// `command` until `budget` words have been read, and returns the words left.
/// When `command` returns `true`, it already parsed the command's script text
/// (such as `bash -c "…"`), so double-quoted `$(…)` substitutions from that
/// command are not read a second time.
pub(super) fn commands(
    script: &str,
    budget: usize,
    command: &mut impl FnMut(&[&str], u8) -> bool,
) -> usize {
    commands_inner(script, budget, 0, command)
}

fn commands_inner(
    script: &str,
    budget: usize,
    depth: u8,
    command: &mut impl FnMut(&[&str], u8) -> bool,
) -> usize {
    let cleaned = script
        .contains("<<")
        .then(|| without_here_documents(script));
    let script = cleaned.as_deref().unwrap_or(script);
    let mut reader = Reader {
        budget,
        words: Vec::new(),
        word: String::new(),
        quoted: false,
        substitutions: Vec::new(),
    };
    let mut quote: Option<char> = None;
    let mut chars = script.chars().peekable();
    while let Some(c) = chars.next() {
        if reader.budget == 0 {
            break;
        }
        match quote {
            Some(open) if c == open => quote = None,
            Some('"') if c == '\\' => reader.word.extend(chars.next()),
            Some('"') if c == '$' && chars.peek() == Some(&'(') => {
                reader.word.push(c);
                if let Some(open) = chars.next() {
                    reader.word.push(open);
                }
                let (body, closed) = take_substitution(&mut chars);
                reader.word.push_str(&body);
                if closed {
                    reader.word.push(')');
                    // `$((…))` is arithmetic expansion, not a command.
                    if !body.is_empty() && !body.starts_with('(') {
                        reader.substitutions.push(body);
                    }
                }
            }
            Some(_) => reader.word.push(c),
            None => match c {
                '\'' | '"' => {
                    quote = Some(c);
                    reader.quoted = true;
                }
                // A backslash before a line break continues the line.
                '\\' => reader
                    .word
                    .extend(chars.next().filter(|next| *next != '\n')),
                '$' if chars.peek() == Some(&'{') => {
                    reader.word.push(c);
                    for c in chars.by_ref() {
                        reader.word.push(c);
                        if c == '}' {
                            break;
                        }
                    }
                }
                // A shell comment starts only at the beginning of a word.
                '#' if reader.word.is_empty() && !reader.quoted => {
                    for c in chars.by_ref() {
                        if matches!(c, '\n' | '\r') {
                            break;
                        }
                    }
                    reader.end_command(depth, command);
                }
                '&' if reader.word.ends_with(['>', '<']) => reader.word.push(c),
                c if is_separator(c) => {
                    reader.end_word();
                    reader.end_command(depth, command);
                }
                c if c.is_whitespace() => reader.end_word(),
                c => reader.word.push(c),
            },
        }
    }
    reader.end_word();
    reader.end_command(depth, command);
    reader.budget
}

/// Reads the body of a `$(…)` command substitution after `$(` has been
/// consumed, tracking nested parentheses, quotes, and escapes. Returns the
/// inner text and whether its matching `)` was found.
fn take_substitution(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> (String, bool) {
    let mut body = String::new();
    let mut depth: u32 = 1;
    let mut quote: Option<char> = None;
    while let Some(c) = chars.next() {
        match quote {
            Some(open) if c == open => {
                quote = None;
                body.push(c);
            }
            Some('"') if c == '\\' => {
                body.push(c);
                if let Some(next) = chars.next() {
                    body.push(next);
                }
            }
            Some(_) => body.push(c),
            None => match c {
                '\'' | '"' => {
                    quote = Some(c);
                    body.push(c);
                }
                '\\' => {
                    body.push(c);
                    if let Some(next) = chars.next() {
                        body.push(next);
                    }
                }
                '#' if body.is_empty() || body.ends_with(char::is_whitespace) => {
                    body.push(c);
                    for c in chars.by_ref() {
                        body.push(c);
                        if matches!(c, '\n' | '\r') {
                            break;
                        }
                    }
                }
                '(' => {
                    depth = depth.saturating_add(1);
                    body.push(c);
                }
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        return (body, true);
                    }
                    body.push(c);
                }
                _ => body.push(c),
            },
        }
    }
    (body, false)
}

/// `script` without the bodies of its here-documents (`<<EOF` … `EOF`),
/// which are data rather than commands.
fn without_here_documents(script: &str) -> String {
    let mut kept = String::with_capacity(script.len());
    let mut pending: Vec<(String, bool)> = Vec::new();
    let mut lines = script.split_inclusive('\n');
    while let Some(line) = lines.next() {
        kept.push_str(line);
        pending.extend(delimiters(line));
        for (delimiter, tabs) in pending.drain(..) {
            for body in lines.by_ref() {
                let body = body.trim_end_matches(['\n', '\r']);
                let body = if tabs {
                    body.trim_start_matches('\t')
                } else {
                    body
                };
                if body == delimiter {
                    break;
                }
            }
        }
    }
    kept
}

/// The here-document delimiters started on `line`, ignoring `<<` inside
/// quotes or comments and `<<<` here-strings.
fn delimiters(line: &str) -> Vec<(String, bool)> {
    let mut found = Vec::new();
    let mut quote = None;
    let mut chars = line.char_indices().peekable();
    while let Some((at, ch)) = chars.next() {
        match (quote, ch) {
            (Some(open), ch) if ch == open => quote = None,
            (Some('"'), '\\') => {
                chars.next();
            }
            (Some(_), _) => {}
            (None, '\'' | '"') => quote = Some(ch),
            (None, '\\') => {
                chars.next();
            }
            (None, '#') if at == 0 || line[..at].ends_with(char::is_whitespace) => break,
            (None, '<') if line[at..].starts_with("<<<") => {
                while chars.next_if(|&(_, ch)| ch == '<').is_some() {}
            }
            (None, '<') if line[at..].starts_with("<<") => {
                chars.next();
                let after = &line[at + 2..];
                let (tabs, after) = match after.strip_prefix('-') {
                    Some(after) => (true, after),
                    None => (false, after),
                };
                let word: String = after
                    .trim_start()
                    .chars()
                    .take_while(|ch| {
                        !ch.is_whitespace() && !matches!(ch, ';' | '&' | '|' | ')' | '<' | '>')
                    })
                    .filter(|ch| !matches!(ch, '\'' | '"' | '\\'))
                    .collect();
                if !word.is_empty() {
                    found.push((word, tabs));
                }
            }
            (None, _) => {}
        }
    }
    found
}

struct Reader {
    budget: usize,
    words: Vec<String>,
    word: String,
    /// The word so far had quotes, so it is a word even when empty.
    quoted: bool,
    /// Bodies of double-quoted `$(…)` command substitutions seen in this
    /// simple command, read once the command itself has been inspected.
    substitutions: Vec<String>,
}

impl Reader {
    fn end_word(&mut self) {
        if (!self.word.is_empty() || self.quoted) && self.budget > 0 {
            self.words.push(std::mem::take(&mut self.word));
            self.budget -= 1;
        }
        self.word.clear();
        self.quoted = false;
    }

    fn end_command(&mut self, depth: u8, command: &mut impl FnMut(&[&str], u8) -> bool) {
        let subs = std::mem::take(&mut self.substitutions);
        let skip_subs = if !self.words.is_empty() {
            let words: Vec<&str> = self.words.iter().map(String::as_str).collect();
            let skip = command(&words, depth);
            self.words.clear();
            skip
        } else {
            false
        };
        if !skip_subs && depth < MAX_SUBST_DEPTH {
            for sub in subs {
                if self.budget == 0 {
                    break;
                }
                self.budget = commands_inner(&sub, self.budget, depth + 1, command);
            }
        }
    }
}

/// Where a command ends and the next begins, including inside `$(…)` and
/// braces, so each check is read on its own.
fn is_separator(c: char) -> bool {
    matches!(
        c,
        ';' | '&' | '|' | '(' | ')' | '`' | '{' | '}' | '\n' | '\r'
    )
}
