//! What the Library section shows, prepared off the UI thread or from what
//! was: pages of items, and the rows they lay out in.
use super::Error;
use chrono::{DateTime, Local, NaiveDate};
use gpui::{Image, ImageFormat};
use sheprd_library::{Filter, Item, Kind, Library, Listing, MAX_LIMIT};
use std::{collections::HashMap, path::Path, sync::Arc};
use uuid::Uuid;

/// Items read at first and with each further page.
pub(super) const PAGE: usize = 120;
/// The width a card is laid out for, with captions and without.
const CARD: f32 = 210.;
const COMPACT: f32 = 132.;
/// The most cards across.
const MAX_COLUMNS: usize = 12;

/// Items with their previews.
#[derive(Clone, Debug, Default)]
pub(crate) struct Loaded {
    pub(crate) listing: Listing,
    pub(crate) thumbs: HashMap<Uuid, Arc<Image>>,
}

/// Reads at least `count` items matching `filter`, and their thumbnails
/// except those in `known`.
pub(super) fn read(
    path: &Path,
    filter: &Filter,
    count: usize,
    known: &HashMap<Uuid, Arc<Image>>,
) -> Result<Loaded, Error> {
    let Some(library) = Library::open_read_only(path)? else {
        return Ok(Loaded::default());
    };
    let mut listing = library.listing(filter, count.min(MAX_LIMIT))?;
    while listing.more
        && listing.items.len() < count
        && let Some(last) = listing.items.last()
    {
        let next = Filter {
            before: Some((last.at, last.id)),
            ..filter.clone()
        };
        let page = library.listing(&next, MAX_LIMIT)?;
        listing.more = page.more;
        listing.items.extend(page.items);
    }
    let mut thumbs = HashMap::new();
    for item in listing.items.iter().filter(|item| item.has_thumb) {
        if let Some(image) = known.get(&item.id) {
            thumbs.insert(item.id, image.clone());
        } else if let Some(jpeg) = library.thumb(item.id)? {
            let image = Image::from_bytes(ImageFormat::Jpeg, jpeg);
            thumbs.insert(item.id, Arc::new(image));
        }
    }
    Ok(Loaded { listing, thumbs })
}

/// One row of the list, by indexes into the items.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Row {
    Day {
        day: NaiveDate,
        count: usize,
    },
    /// Pictures and pages side by side.
    Cards(Vec<usize>),
    /// A file or a link.
    Line(usize),
}

pub(super) fn columns(width: f32, compact: bool) -> usize {
    let card = if compact { COMPACT } else { CARD };
    // The quotient is small and positive, so the cast keeps its whole part.
    ((width / card) as usize).clamp(1, MAX_COLUMNS)
}

pub(super) fn day_of(at: i64) -> NaiveDate {
    DateTime::from_timestamp_millis(at)
        .unwrap_or_default()
        .with_timezone(&Local)
        .date_naive()
}

/// The rows `items` take, `columns` cards across: under each day its cards,
/// then its files and links.
pub(super) fn rows(items: &[Item], columns: usize) -> Vec<Row> {
    let mut rows = Vec::new();
    let mut start = 0;
    while let Some(first) = items.get(start) {
        let day = day_of(first.at);
        let end = items[start..]
            .iter()
            .position(|item| day_of(item.at) != day)
            .map_or(items.len(), |offset| start + offset);
        rows.push(Row::Day {
            day,
            count: end - start,
        });
        let (cards, lines): (Vec<usize>, Vec<usize>) = (start..end)
            .partition(|index| matches!(items[*index].kind, Kind::Media | Kind::Mockup));
        rows.extend(
            cards
                .chunks(columns.max(1))
                .map(|cards| Row::Cards(cards.to_vec())),
        );
        rows.extend(lines.into_iter().map(Row::Line));
        start = end;
    }
    rows
}

/// The items on the rows `range` covers.
pub(super) fn items_in(rows: &[Row], range: std::ops::Range<usize>) -> Vec<usize> {
    rows.get(range.start.min(rows.len())..range.end.min(rows.len()))
        .unwrap_or_default()
        .iter()
        .flat_map(|row| match row {
            Row::Day { .. } => Vec::new(),
            Row::Cards(cards) => cards.clone(),
            Row::Line(index) => vec![*index],
        })
        .collect()
}
