//! A row's words: an agent's reply without its directives, and inline
//! Markdown as plain text with the spans of code in it. The phone apps read
//! rows by the same rules (`AgentMessage.rowLine` and `RowMarkdown`).

use sheprd_chat_protocol::directive;

/// `answer`, already on one line, without the directives that only mean
/// something drawn in a chat, and with size marks (`:big[…]`) as their text.
pub(crate) fn row_line(answer: &str) -> String {
    let words: Vec<&str> = answer
        .split(' ')
        .filter(|word| !word.is_empty())
        .take_while(|word| *word != "::next")
        .filter(|word| {
            *word != "::cue" && !(word.starts_with("::") && directive::line(word).is_some())
        })
        .collect();
    without_sizes(&words.join(" "))
}

/// The steps a size mark may name, as the chat draws them.
const SIZES: [&str; 4] = [":small[", ":big[", ":huge[", ":giant["];

/// `line` with its size marks as their text. A mark opens only where no word
/// or path runs into it, never in code; one never closed loses only its
/// opening.
fn without_sizes(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    // Each open mark's count of its own brackets still open.
    let mut open: Vec<usize> = Vec::new();
    let mut rest = line;
    while let Some(ch) = rest.chars().next() {
        if ch == '`'
            && let Some(end) = rest[1..].find('`')
        {
            let (code, after) = rest.split_at(end + 2);
            out.push_str(code);
            rest = after;
            continue;
        }
        let fresh = out
            .chars()
            .next_back()
            .is_none_or(|ch| !ch.is_alphanumeric() && ch != '/');
        if fresh && let Some(after) = SIZES.iter().find_map(|mark| rest.strip_prefix(mark)) {
            open.push(1);
            rest = after;
            continue;
        }
        rest = &rest[ch.len_utf8()..];
        if let Some(depth) = open.last_mut() {
            match ch {
                '[' => *depth += 1,
                ']' => *depth -= 1,
                _ => {}
            }
            if *depth == 0 {
                open.pop();
                continue;
            }
        }
        out.push(ch);
    }
    out
}

/// Text as a row draws it.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Plain {
    pub text: String,
    /// Its spans of code, as character positions from 1, both ends included.
    pub code: Vec<(usize, usize)>,
}

/// Inline Markdown as plain text. A mark without its pair stays as written.
pub fn plain(markdown: &str) -> Plain {
    let source: Vec<char> = markdown.chars().collect();
    let mut out = Output::default();
    parse(&source, 0, &mut out);
    Plain {
        text: out.text,
        code: out.code,
    }
}

/// Emphasis nested deeper than this stays as written.
const MAX_DEPTH: usize = 4;

#[derive(Default)]
struct Output {
    text: String,
    length: usize,
    code: Vec<(usize, usize)>,
}

impl Output {
    fn push(&mut self, chars: &[char]) {
        self.text.extend(chars);
        self.length += chars.len();
    }
}

/// Where `mark` next starts in `source` at or after `from`.
fn find(source: &[char], from: usize, mark: &[char]) -> Option<usize> {
    (from..=source.len().checked_sub(mark.len())?).find(|at| source[*at..].starts_with(mark))
}

/// Where the emphasis opened at `at` by `mark` closes, when it wraps words:
/// no space inside either end, and `_` only at a word's edges.
fn closer(source: &[char], at: usize, mark: &[char]) -> Option<usize> {
    let start = at + mark.len();
    let word = |at: Option<&char>| at.is_some_and(|ch| ch.is_alphanumeric());
    if source.get(start).is_none_or(|ch| ch.is_whitespace()) {
        return None;
    }
    let mut from = start + 1;
    while let Some(end) = find(source, from, mark) {
        // `**` inside a `*` span is another mark, not this one's end.
        let run = source[end..]
            .iter()
            .take_while(|ch| **ch == mark[0])
            .count();
        let fits = run == mark.len() || (run > mark.len() && mark.len() == 2);
        let edges = mark[0] != '_'
            || !(at > 0 && word(source.get(at - 1)) || word(source.get(end + mark.len())));
        if fits && edges && !source[end - 1].is_whitespace() {
            return Some(end);
        }
        from = end + run;
    }
    None
}

fn parse(source: &[char], depth: usize, out: &mut Output) {
    let mut at = 0;
    while at < source.len() {
        let rest = &source[at..];
        let fresh = at == 0 || source[at - 1].is_whitespace();
        match rest[0] {
            '\\' if rest.get(1).is_some_and(char::is_ascii_punctuation) => {
                out.push(&rest[1..2]);
                at += 2;
                continue;
            }
            // A heading flattened onto the line keeps its words alone.
            '#' if fresh => {
                let run = rest.iter().take_while(|ch| **ch == '#').count();
                if run <= 6 && rest.get(run) == Some(&' ') {
                    at += run + 1;
                    continue;
                }
            }
            '`' => {
                let run = rest.iter().take_while(|ch| **ch == '`').count();
                if let Some(end) =
                    find(source, at + run, &rest[..run]).filter(|end| *end > at + run)
                {
                    let start = out.length + 1;
                    out.push(&source[at + run..end]);
                    out.code.push((start, out.length));
                    at = end + run;
                    continue;
                }
                out.push(&rest[..run]);
                at += run;
                continue;
            }
            mark @ ('*' | '_') if depth < MAX_DEPTH => {
                let length = if rest.get(1) == Some(&mark) { 2 } else { 1 };
                if let Some(end) = closer(source, at, &rest[..length]) {
                    parse(&source[at + length..end], depth + 1, out);
                    at = end + length;
                    continue;
                }
                out.push(&rest[..length]);
                at += length;
                continue;
            }
            '[' | '!' if depth < MAX_DEPTH => {
                let open = at + usize::from(rest[0] == '!');
                if let Some((label, end)) = link(source, open) {
                    parse(label, depth + 1, out);
                    at = end;
                    continue;
                }
            }
            _ => {}
        }
        out.push(&rest[..1]);
        at += 1;
    }
}

/// The label of the `[label](destination)` at `open`, and where it ends.
fn link(source: &[char], open: usize) -> Option<(&[char], usize)> {
    if source.get(open) != Some(&'[') {
        return None;
    }
    let middle = find(source, open + 1, &[']', '('])?;
    let label = &source[open + 1..middle];
    let end = find(source, middle + 2, &[')'])?;
    (!label.is_empty() && !label.contains(&'[')).then_some((label, end + 1))
}
