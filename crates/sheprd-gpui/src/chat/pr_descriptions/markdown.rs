//! A pull request description split for drawing. The chat's Markdown
//! renderer draws the prose; what it has no form for is taken out first:
//! pictures, alone or in a table comparing them, and the HTML GitHub
//! descriptions use around them. No HTML is run: tags only leave their text.

use pulldown_cmark::{Event, LinkType, Options, Parser, Tag, TagEnd};
use std::{collections::BTreeMap, fmt::Write as _, ops::Range};

/// Pictures one description shows; the rest are left out.
pub(crate) const MAX_PICTURES: usize = 24;
/// Cells a grid of pictures has at most; a larger table stays Markdown, with
/// its pictures after it.
const MAX_CELLS: usize = 200;
/// Characters of the summary a rail shows of a description.
const LEAD: usize = 400;
/// Bytes of prose drawn as one piece, well within what the renderer takes.
const MAX_PROSE: usize = 12 * 1024;
/// The longest tag looked at; anything longer is left as text.
const MAX_TAG: usize = 2048;
/// Tags whose text stays while they go. Any other is left as written, so
/// prose such as `Vec<T>` keeps its angle brackets.
const TAGS: &[&str] = &[
    "a",
    "b",
    "blockquote",
    "br",
    "center",
    "code",
    "details",
    "div",
    "em",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "hr",
    "i",
    "img",
    "kbd",
    "li",
    "ol",
    "p",
    "picture",
    "pre",
    "source",
    "span",
    "strong",
    "sub",
    "summary",
    "sup",
    "table",
    "tbody",
    "td",
    "th",
    "thead",
    "tr",
    "ul",
    "video",
];

/// A picture the description links.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Shot {
    pub(crate) alt: String,
    pub(crate) src: String,
    /// The width its HTML asks for, in points.
    pub(crate) width: Option<f32>,
}

/// One cell of a grid: its words, as Markdown, over its pictures.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Cell {
    pub(crate) shots: Vec<Shot>,
    pub(crate) text: String,
}

/// The definitions links use, by the label they name them with.
type Definitions = BTreeMap<String, String>;

/// Adds to `text` the definitions its links use, which stood elsewhere.
fn define(text: &mut String, definitions: &Definitions) {
    for (label, to) in definitions {
        let to = to.replace('\\', "\\\\").replace('&', "&amp;");
        let to = to.replace('<', "\\<").replace('>', "\\>");
        let _ = write!(text, "\n\n[{label}]: <{to}>");
    }
}

/// `range` of `body` with `cuts` replaced.
fn without(body: &str, range: Range<usize>, cuts: &mut [(Range<usize>, String)]) -> String {
    let mut text = String::with_capacity(range.len());
    let mut at = range.start;
    cuts.sort_by_key(|(range, _)| (range.start, std::cmp::Reverse(range.end)));
    for (range, with) in cuts {
        // One inside another is already gone.
        if range.start >= at {
            text.push_str(&body[at..range.start]);
            text.push_str(with);
            at = range.end;
        }
    }
    text.push_str(body.get(at..range.end).unwrap_or_default());
    text
}

/// A table cell's source as Markdown of its own.
fn cell(source: &str, definitions: &Definitions) -> String {
    let source = source.trim().replace("\\|", "|");
    if source.is_empty() {
        return source;
    }
    // What would start a heading, a quote, or a list is only text in a cell.
    let block = source.starts_with(['#', '>', '-', '+', '=']) || source.starts_with("* ");
    let mut text = if block { format!("\\{source}") } else { source };
    define(&mut text, definitions);
    text
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Piece {
    /// Pictures side by side, under their column titles when they have any.
    Grid {
        head: Vec<String>,
        rows: Vec<Vec<Cell>>,
    },
    /// Markdown the chat's renderer draws.
    Prose(String),
}

fn options() -> Options {
    Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS
}

/// The value of `name` in a tag's text, quoted or bare.
fn attribute(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let mut from = 0;
    while let Some(found) = lower[from..].find(name) {
        let at = from + found;
        from = at + name.len();
        let whole = lower[..at].ends_with(|c: char| c.is_whitespace() || c == '"' || c == '\'');
        let Some(value) = tag[from..].trim_start().strip_prefix('=') else {
            continue;
        };
        if !whole {
            continue;
        }
        let value = value.trim_start();
        let value = match value.chars().next()? {
            quote @ ('"' | '\'') => value[1..].split(quote).next()?,
            _ => value
                .split(|c: char| c.is_whitespace() || c == '>')
                .next()?,
        };
        return Some(value.replace("&amp;", "&"));
    }
    None
}

/// Makes what `text` holds from `at` on a fold's title.
fn title(text: &mut String, at: usize) {
    let title = text.split_off(at);
    let title = title.trim();
    if !title.is_empty() {
        text.push_str("\n\n**");
        text.push_str(title);
        text.push_str("**\n\n");
    }
}

/// HTML's text with its known tags gone, and the pictures it had. One pass
/// without recursion: anyone may write a description, nested as they like.
fn html(source: &str, shots: &mut Vec<Shot>) -> String {
    let mut text = String::with_capacity(source.len());
    // Where the open fold's title starts in `text`.
    let mut fold: Option<usize> = None;
    let mut rest = source;
    while let Some(open) = rest.find('<') {
        text.push_str(&rest[..open]);
        rest = &rest[open..];
        if let Some(comment) = rest.strip_prefix("<!--") {
            rest = comment.find("-->").map_or("", |end| &comment[end + 3..]);
            continue;
        }
        let name: String = rest[1..]
            .trim_start_matches('/')
            .chars()
            .take_while(char::is_ascii_alphanumeric)
            .collect::<String>()
            .to_ascii_lowercase();
        // Looked for no further than a tag goes, however many are unclosed.
        let end = rest.bytes().take(MAX_TAG + 1).position(|byte| byte == b'>');
        let Some(end) = end.filter(|_| TAGS.contains(&name.as_str())) else {
            text.push('<');
            rest = &rest[1..];
            continue;
        };
        let tag = &rest[..end];
        let closing = rest.starts_with("</");
        match name.as_str() {
            "img" => {
                if let Some(src) = attribute(tag, "src") {
                    shots.push(Shot {
                        alt: attribute(tag, "alt").unwrap_or_default(),
                        src,
                        width: attribute(tag, "width")
                            .and_then(|width| width.trim_end_matches("px").parse().ok())
                            .filter(|width: &f32| *width >= 1.),
                    });
                }
            }
            "br" => text.push('\n'),
            // A fold's title leads what it holds, which always shows.
            "summary" if closing => {
                if let Some(at) = fold.take() {
                    title(&mut text, at);
                }
            }
            "summary" => {
                fold.get_or_insert(text.len());
            }
            "td" | "th" | "li" | "p" | "tr" if closing => text.push('\n'),
            _ => {}
        }
        rest = &rest[end + 1..];
    }
    text.push_str(rest);
    if let Some(at) = fold {
        title(&mut text, at);
    }
    text
}

/// A top-level block being read.
struct Top {
    /// What to leave out of its source, and what goes there instead.
    cuts: Vec<(Range<usize>, String)>,
    /// Whether an HTML block is open, already read whole.
    html: bool,
    /// Whether the open link holds words, not only a picture.
    link_words: bool,
    definitions: Definitions,
    range: Range<usize>,
    shots: Vec<Shot>,
    table: Option<Table>,
}

#[derive(Default)]
struct Table {
    /// The cuts of the block already used by earlier cells.
    cuts: usize,
    cells: usize,
    definitions: Definitions,
    head: Vec<String>,
    /// The open cell's words alone, for a title.
    plain: String,
    plains: Vec<String>,
    row: Vec<Cell>,
    rows: Vec<Vec<Cell>>,
    shots: Vec<Shot>,
}

/// What a description is split into so far.
struct Pieces {
    /// Those the last prose uses, added once it is whole.
    definitions: Definitions,
    /// Pictures still taken.
    left: usize,
    pieces: Vec<Piece>,
}

impl Pieces {
    fn close(&mut self) {
        let definitions = std::mem::take(&mut self.definitions);
        if let Some(Piece::Prose(prose)) = self.pieces.last_mut() {
            define(prose, &definitions);
        }
    }

    fn grid(&mut self, head: Vec<String>, rows: Vec<Vec<Cell>>) {
        self.close();
        self.pieces.push(Piece::Grid { head, rows });
    }

    fn keep(&mut self, shots: &mut Vec<Shot>) {
        shots.truncate(self.left);
        self.left -= shots.len();
    }

    fn prose(&mut self, text: &str, definitions: Definitions) {
        match self.pieces.last_mut() {
            Some(Piece::Prose(prose)) if prose.len() + text.len() <= MAX_PROSE => {
                prose.push_str("\n\n");
                prose.push_str(text);
            }
            _ => {
                self.close();
                self.pieces.push(Piece::Prose(text.to_owned()));
            }
        }
        self.definitions.extend(definitions);
    }
}

/// `body` split at its pictures, in order.
pub(crate) fn split(body: &str) -> Vec<Piece> {
    let mut pieces = Pieces {
        definitions: Definitions::new(),
        left: MAX_PICTURES,
        pieces: Vec::new(),
    };
    let mut depth = 0usize;
    let mut top: Option<Top> = None;
    // The picture whose alternative text is being read, and where it starts.
    let mut picture: Option<(usize, Shot)> = None;
    for (event, range) in Parser::new_ext(body, options()).into_offset_iter() {
        if depth == 0 && !matches!(event, Event::End(_)) {
            top = Some(Top {
                cuts: Vec::new(),
                html: false,
                link_words: false,
                definitions: Definitions::new(),
                range: range.clone(),
                shots: Vec::new(),
                table: None,
            });
        }
        let Some(block) = top.as_mut() else {
            continue;
        };
        match &event {
            Event::Start(tag) => {
                depth += 1;
                match tag {
                    Tag::Table(_) => block.table = Some(Table::default()),
                    Tag::Link {
                        link_type,
                        dest_url,
                        id,
                        ..
                    } => {
                        block.link_words = false;
                        if matches!(
                            link_type,
                            LinkType::Reference | LinkType::Collapsed | LinkType::Shortcut
                        ) {
                            let (label, to) = (id.to_string(), dest_url.to_string());
                            if let Some(table) = &mut block.table {
                                table.definitions.insert(label.clone(), to.clone());
                            }
                            block.definitions.insert(label, to);
                        }
                    }
                    // Read whole: a comment may span its lines.
                    Tag::HtmlBlock => {
                        block.html = true;
                        let text = html(&body[range.clone()], &mut block.shots);
                        let text: Vec<_> = text.lines().map(str::trim_start).collect();
                        block.cuts.push((range.clone(), text.join("\n")));
                    }
                    Tag::Image { dest_url, .. } if picture.is_none() => {
                        let shot = Shot {
                            alt: String::new(),
                            src: dest_url.to_string(),
                            width: None,
                        };
                        picture = Some((depth, shot));
                        block.cuts.push((range.clone(), String::new()));
                    }
                    _ => {}
                }
            }
            Event::End(tag) => {
                if let Some((_, shot)) = picture.take_if(|(at, _)| *at == depth) {
                    match &mut block.table {
                        Some(table) => table.shots.push(shot),
                        None => block.shots.push(shot),
                    }
                }
                depth = depth.saturating_sub(1);
                match tag {
                    // A link around a picture goes with it.
                    TagEnd::Link
                        if !block.link_words
                            && block
                                .table
                                .as_ref()
                                .map_or(&block.shots, |table| &table.shots)
                                .last()
                                .is_some() =>
                    {
                        block.cuts.push((range.clone(), String::new()));
                    }
                    TagEnd::HtmlBlock => block.html = false,
                    _ => {}
                }
                if let Some(table) = &mut block.table {
                    match tag {
                        TagEnd::TableCell => {
                            let from = std::mem::replace(&mut table.cuts, block.cuts.len());
                            let mut cuts = block.cuts[from..].to_vec();
                            let source = without(body, range.clone(), &mut cuts);
                            table.cells += 1;
                            table.plains.push(std::mem::take(&mut table.plain));
                            table.row.push(Cell {
                                shots: std::mem::take(&mut table.shots),
                                text: cell(&source, &std::mem::take(&mut table.definitions)),
                            });
                        }
                        TagEnd::TableHead => {
                            // Pictures in the title row are a row themselves.
                            let row = std::mem::take(&mut table.row);
                            let plains = std::mem::take(&mut table.plains);
                            if row.iter().any(|cell| !cell.shots.is_empty()) {
                                table.rows.push(row);
                            } else {
                                table.head = plains;
                            }
                        }
                        TagEnd::TableRow => {
                            table.plains.clear();
                            table.rows.push(std::mem::take(&mut table.row));
                        }
                        _ => {}
                    }
                }
            }
            Event::Text(text) | Event::Code(text) => {
                if let Some((_, shot)) = &mut picture {
                    shot.alt.push_str(text);
                    continue;
                }
                block.link_words = true;
                if let Some(table) = &mut block.table {
                    table.plain.push_str(text);
                }
            }
            Event::Html(source) | Event::InlineHtml(source) if !block.html => {
                let mut shots = Vec::new();
                let mut text = html(source, &mut shots);
                match &mut block.table {
                    Some(table) => {
                        // A line break would end the row.
                        text = text.replace('\n', " ");
                        table.plain.push_str(&text);
                        table.shots.append(&mut shots);
                    }
                    None => block.shots.append(&mut shots),
                }
                block.cuts.push((range.clone(), text));
            }
            _ => {}
        }
        if depth == 0
            && let Some(block) = top.take()
        {
            finish(body, block, &mut pieces);
        }
    }
    pieces.close();
    pieces.pieces
}

/// Adds a finished block: its prose without its pictures, then those.
fn finish(body: &str, mut block: Top, pieces: &mut Pieces) {
    if let Some(mut table) = block.table {
        let pictured = table
            .rows
            .iter()
            .flatten()
            .any(|cell| !cell.shots.is_empty());
        if pictured && table.cells <= MAX_CELLS {
            for cell in table.rows.iter_mut().flatten() {
                pieces.keep(&mut cell.shots);
            }
            pieces.grid(table.head, table.rows);
            return;
        }
        let cells = table.rows.into_iter().flatten();
        block.shots.extend(cells.flat_map(|cell| cell.shots));
    }
    let text = without(body, block.range, &mut block.cuts);
    let text = text.trim_matches('\n');
    if !text.trim().is_empty() {
        pieces.prose(text, block.definitions);
    }
    let mut shots = block.shots;
    pieces.keep(&mut shots);
    if !shots.is_empty() {
        let cells: Vec<Cell> = shots
            .into_iter()
            .map(|shot| Cell {
                shots: vec![shot],
                text: String::new(),
            })
            .collect();
        pieces.grid(Vec::new(), cells.chunks(2).map(<[Cell]>::to_vec).collect());
    }
}

/// The addresses of `body`'s pictures, each once.
pub(crate) fn sources(body: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for piece in split(body) {
        let Piece::Grid { rows, .. } = piece else {
            continue;
        };
        for shot in rows.into_iter().flatten().flat_map(|cell| cell.shots) {
            if !found.contains(&shot.src) {
                found.push(shot.src);
            }
        }
    }
    found
}

/// The description's first words of prose, for a glance: its first
/// paragraph, or its first list item when it opens with a list.
pub(crate) fn lead(body: &str) -> Option<String> {
    let mut text = String::new();
    // Headings, code, tables, and alternative text say little on their own.
    let mut skipped = 0usize;
    let mut open = false;
    for event in Parser::new_ext(body, options()) {
        match event {
            Event::Start(
                Tag::Heading { .. } | Tag::CodeBlock(_) | Tag::Table(_) | Tag::Image { .. },
            ) => skipped += 1,
            Event::End(TagEnd::Heading(_) | TagEnd::CodeBlock | TagEnd::Table | TagEnd::Image) => {
                skipped = skipped.saturating_sub(1)
            }
            Event::Start(Tag::Paragraph | Tag::Item) if skipped == 0 => open = true,
            Event::End(TagEnd::Paragraph | TagEnd::Item) => {
                if !text.trim().is_empty() {
                    break;
                }
                open = false;
            }
            // A list within an item starts another line.
            Event::Start(Tag::List(_)) if !text.trim().is_empty() => break,
            Event::Text(words) | Event::Code(words) if open && skipped == 0 => {
                text.push_str(&words);
            }
            Event::SoftBreak | Event::HardBreak if open => text.push(' '),
            _ => {}
        }
        if text.len() > LEAD * 4 {
            break;
        }
    }
    let text = crate::notifications::safe_text(text.trim(), LEAD);
    (!text.is_empty()).then_some(text)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests;
