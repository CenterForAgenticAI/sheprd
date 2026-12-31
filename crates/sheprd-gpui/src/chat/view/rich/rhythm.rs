//! The page's rhythm, after iA Writer: prose keeps a book's line length,
//! headings stay near the text's size and bind to what follows them, and
//! the space between blocks says how they relate. Sizes are in ems of the
//! chat's text, so the rhythm holds at every zoom.

pub(super) use crate::chat::rich::heading_scale;
use crate::chat::rich::{Block, Kind};
use pulldown_cmark::HeadingLevel;

/// Widest a line of prose runs at the default reading width, in ems: about
/// 65 to 70 characters, where reading is easiest. Code, tables, and
/// pictures take the whole column.
pub(super) const MEASURE: f32 = 34.;

/// Space above `block` when `previous` comes before it, in ems.
pub(super) fn space_before(previous: Option<&Block>, block: &Block) -> f32 {
    let Some(previous) = previous else {
        return 0.;
    };
    match (kind(previous), kind(block)) {
        // A heading belongs to what follows, so it keeps its distance from
        // what came before and stays close to its own text.
        (_, Some(Kind::Heading(level))) => match level {
            HeadingLevel::H1 | HeadingLevel::H2 => 1.4,
            _ => 1.1,
        },
        (Some(Kind::Heading(_)), _) => 0.35,
        // Items of one list read as one block.
        (Some(item), Some(next)) if is_item(item) && is_item(next) => 0.3,
        _ => 0.75,
    }
}

/// How much larger than the text a page sets a heading, so its sections are
/// found at a glance.
pub(super) fn page_heading_scale(level: HeadingLevel) -> f32 {
    match level {
        HeadingLevel::H1 => 1.6,
        HeadingLevel::H2 => 1.4,
        HeadingLevel::H3 => 1.18,
        _ => 1.,
    }
}

/// Whether a page draws a line under a heading of `level`.
pub(super) fn ruled(level: HeadingLevel) -> bool {
    matches!(level, HeadingLevel::H1 | HeadingLevel::H2)
}

/// [`space_before`] on a page, which has more room between its sections.
pub(super) fn page_space_before(previous: Option<&Block>, block: &Block) -> f32 {
    let Some(previous) = previous else {
        return 0.;
    };
    match (kind(previous), kind(block)) {
        (_, Some(Kind::Heading(level))) if ruled(level) => 1.8,
        (_, Some(Kind::Heading(_))) => 1.5,
        (Some(Kind::Heading(level)), _) if ruled(level) => 0.9,
        (Some(Kind::Heading(_)), _) => 0.6,
        (Some(item), Some(next)) if is_item(item) && is_item(next) => 0.35,
        _ => 1.,
    }
}

/// Whether `block` is prose, which keeps to [`MEASURE`].
pub(super) fn is_prose(block: &Block) -> bool {
    kind(block).is_some_and(|kind| kind != Kind::Rule)
}

fn kind(block: &Block) -> Option<Kind> {
    match block {
        Block::Paragraph { kind, .. } => Some(*kind),
        _ => None,
    }
}

fn is_item(kind: Kind) -> bool {
    matches!(kind, Kind::Bullet | Kind::Numbered(_))
}

#[cfg(test)]
mod tests;
