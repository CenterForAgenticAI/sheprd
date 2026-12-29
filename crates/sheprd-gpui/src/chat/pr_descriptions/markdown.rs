//! A pull request description split for drawing. The chat's Markdown
//! renderer draws the prose; what it has no form for is taken out first:
//! pictures, alone or in a table comparing them, and the HTML GitHub
//! descriptions use around them. No HTML is run: tags only leave their text.

use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use std::ops::Range;

/// Pictures one description shows; the rest are left out.
pub(crate) const MAX_PICTURES: usize = 24;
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

/// One cell of a grid: its words over its pictures.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Cell {
    pub(crate) shots: Vec<Shot>,
    pub(crate) text: String,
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

/// HTML's text with its known tags gone, and the pictures it had.
fn html(source: &str, shots: &mut Vec<Shot>) -> String {
    let mut text = String::with_capacity(source.len());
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
        let end = rest.find('>').filter(|end| *end <= MAX_TAG);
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
            "summary" if !closing => {
                let inner = &rest[end + 1..];
                let close = inner.to_ascii_lowercase().find("</summary>");
                let title = html(&inner[..close.unwrap_or(inner.len())], shots);
                let title = title.trim();
                if !title.is_empty() {
                    text.push_str("\n\n**");
                    text.push_str(title);
                    text.push_str("**\n\n");
                }
                rest = close.map_or("", |close| &inner[close..]);
                continue;
            }
            "td" | "th" | "li" | "p" | "tr" if closing => text.push('\n'),
            _ => {}
        }
        rest = &rest[end + 1..];
    }
    text.push_str(rest);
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
    range: Range<usize>,
    shots: Vec<Shot>,
    table: Option<Table>,
}

#[derive(Default)]
struct Table {
    cell: Cell,
    head: Vec<String>,
    row: Vec<Cell>,
    rows: Vec<Vec<Cell>>,
}

/// `body` split at its pictures, in order.
pub(crate) fn split(body: &str) -> Vec<Piece> {
    let mut pieces: Vec<Piece> = Vec::new();
    let mut left = MAX_PICTURES;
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
                    Tag::Link { .. } => block.link_words = false,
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
                        Some(table) => table.cell.shots.push(shot),
                        None => block.shots.push(shot),
                    }
                }
                depth = depth.saturating_sub(1);
                match tag {
                    // A link around a picture goes with it.
                    TagEnd::Link if !block.link_words && !block.shots.is_empty() => {
                        block.cuts.push((range.clone(), String::new()));
                    }
                    TagEnd::HtmlBlock => block.html = false,
                    _ => {}
                }
                if let Some(table) = &mut block.table {
                    match tag {
                        TagEnd::TableCell => table.row.push(std::mem::take(&mut table.cell)),
                        TagEnd::TableHead => {
                            // Pictures in the title row are a row themselves.
                            let row = std::mem::take(&mut table.row);
                            if row.iter().any(|cell| !cell.shots.is_empty()) {
                                table.rows.push(row);
                            } else {
                                table.head = row.into_iter().map(|cell| cell.text).collect();
                            }
                        }
                        TagEnd::TableRow => table.rows.push(std::mem::take(&mut table.row)),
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
                    table.cell.text.push_str(text);
                }
            }
            Event::Html(source) | Event::InlineHtml(source) if !block.html => {
                let mut shots = Vec::new();
                let mut text = html(source, &mut shots);
                match &mut block.table {
                    Some(table) => {
                        // A line break would end the row.
                        text = text.replace('\n', " ");
                        table.cell.text.push_str(&text);
                        table.cell.shots.append(&mut shots);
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
            finish(body, block, &mut left, &mut pieces);
        }
    }
    pieces
}

/// Adds a finished block: its prose without its pictures, then those.
fn finish(body: &str, mut block: Top, left: &mut usize, pieces: &mut Vec<Piece>) {
    let mut keep = |shots: &mut Vec<Shot>| {
        shots.truncate(*left);
        *left -= shots.len();
    };
    if let Some(mut table) = block.table
        && table
            .rows
            .iter()
            .flatten()
            .any(|cell| !cell.shots.is_empty())
    {
        for cell in table.rows.iter_mut().flatten() {
            keep(&mut cell.shots);
        }
        pieces.push(Piece::Grid {
            head: table.head,
            rows: table.rows,
        });
        return;
    }
    let source = &body[block.range.clone()];
    let mut text = String::with_capacity(source.len());
    let mut at = block.range.start;
    block
        .cuts
        .sort_by_key(|(range, _)| (range.start, std::cmp::Reverse(range.end)));
    for (range, with) in &block.cuts {
        // One inside another is already gone.
        if range.start >= at {
            text.push_str(&body[at..range.start]);
            text.push_str(with);
            at = range.end;
        }
    }
    text.push_str(body.get(at..block.range.end).unwrap_or_default());
    let text = text.trim_matches('\n');
    if !text.trim().is_empty() {
        match pieces.last_mut() {
            Some(Piece::Prose(prose)) if prose.len() + text.len() <= MAX_PROSE => {
                prose.push_str("\n\n");
                prose.push_str(text);
            }
            _ => pieces.push(Piece::Prose(text.to_owned())),
        }
    }
    let mut shots = block.shots;
    keep(&mut shots);
    if !shots.is_empty() {
        let cells: Vec<Cell> = shots
            .into_iter()
            .map(|shot| Cell {
                shots: vec![shot],
                text: String::new(),
            })
            .collect();
        pieces.push(Piece::Grid {
            head: Vec::new(),
            rows: cells.chunks(2).map(<[Cell]>::to_vec).collect(),
        });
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
mod tests;
