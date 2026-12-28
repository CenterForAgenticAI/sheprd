//! Keeps bare web addresses whole. pulldown-cmark splits text at every
//! character that could open or close a mark, such as the `_` in
//! `https://x.com/name_/status/1`, and reads `/_draft_/` as emphasis.

use pulldown_cmark::{CowStr, Event, Tag, TagEnd};
use std::ops::Range;

type Spanned<'a> = (Event<'a>, Range<usize>);

/// `events` of `source` with adjacent text joined, and with the marks that
/// lie wholly inside a bare web address put back as its text.
pub(super) fn join<'a>(source: &'a str, events: Vec<Spanned<'a>>) -> Vec<Spanned<'a>> {
    let mut joined: Vec<Spanned<'a>> = Vec::with_capacity(events.len());
    // The run of adjacent text events, kept apart so joining stays linear.
    let mut run = String::new();
    let mut span = 0..0;
    // Where the last bare address seen starts and ends in `source`.
    let mut address = 0..0;
    let mut links = 0_usize;
    for (event, range) in events {
        let inside = links == 0 && address.start <= range.start && range.end <= address.end;
        let event = if inside {
            literal(source, event, &range)
        } else {
            event
        };
        if let Event::Text(text) = event {
            if links == 0
                && range.start >= address.end
                && let Some(found) = last_address(source, &range)
            {
                address = found;
            }
            if run.is_empty() {
                span.start = range.start;
            }
            span.end = range.end;
            run.push_str(&text);
            continue;
        }
        match event {
            Event::Start(Tag::Link { .. }) => links += 1,
            Event::End(TagEnd::Link) => links = links.saturating_sub(1),
            _ => {}
        }
        if !run.is_empty() {
            joined.push((Event::Text(std::mem::take(&mut run).into()), span.clone()));
        }
        joined.push((event, range));
    }
    if !run.is_empty() {
        joined.push((Event::Text(run.into()), span));
    }
    joined
}

/// The last bare address that starts in the text at `range`, up to the
/// whitespace, tag, or table cell edge that ends it.
fn last_address(source: &str, range: &Range<usize>) -> Option<Range<usize>> {
    let text = source.get(range.clone())?;
    let start = range.start + text.rfind("https://").max(text.rfind("http://"))?;
    let rest = &source[start..];
    let len = rest
        .find(|ch: char| ch.is_whitespace() || matches!(ch, '<' | '|'))
        .unwrap_or(rest.len());
    Some(start..start + len)
}

/// A mark inside an address as the characters it was written with; any other
/// event unchanged.
fn literal<'a>(source: &'a str, event: Event<'a>, range: &Range<usize>) -> Event<'a> {
    let written = &source[range.clone()];
    let text = match &event {
        Event::Start(Tag::Emphasis) => &written[..1],
        Event::End(TagEnd::Emphasis) => &written[written.len() - 1..],
        Event::Start(Tag::Strong) => &written[..2],
        Event::End(TagEnd::Strong) => &written[written.len() - 2..],
        // Struck text is wrapped in one `~` or two.
        Event::Start(Tag::Strikethrough) => &written[..tildes(written)],
        Event::End(TagEnd::Strikethrough) => &written[written.len() - tildes(written)..],
        Event::InlineMath(_) => written,
        _ => return event,
    };
    Event::Text(CowStr::Borrowed(text))
}

fn tildes(written: &str) -> usize {
    if written.starts_with("~~") { 2 } else { 1 }
}
