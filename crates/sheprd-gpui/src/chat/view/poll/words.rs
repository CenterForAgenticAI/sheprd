//! A shell script's simple commands, each as its words, the way a shell
//! would split them: quotes and backslashes keep separators and spaces
//! inside one word, `${…}` stays whole, and a redirection such as `2>&1`
//! does not end a command. Only what is read is bounded; nothing is run.

/// Reads `script`, handing each simple command's words to `command` until
/// `budget` words have been read, and returns the words left.
pub(super) fn commands(script: &str, budget: usize, command: &mut impl FnMut(&[&str])) -> usize {
    let mut reader = Reader {
        budget,
        words: Vec::new(),
        word: String::new(),
        quoted: false,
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
                '&' if reader.word.ends_with(['>', '<']) => reader.word.push(c),
                c if is_separator(c) => {
                    reader.end_word();
                    reader.end_command(command);
                }
                c if c.is_whitespace() => reader.end_word(),
                c => reader.word.push(c),
            },
        }
    }
    reader.end_word();
    reader.end_command(command);
    reader.budget
}

struct Reader {
    budget: usize,
    words: Vec<String>,
    word: String,
    /// The word so far had quotes, so it is a word even when empty.
    quoted: bool,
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

    fn end_command(&mut self, command: &mut impl FnMut(&[&str])) {
        if !self.words.is_empty() {
            let words: Vec<&str> = self.words.iter().map(String::as_str).collect();
            command(&words);
            self.words.clear();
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
