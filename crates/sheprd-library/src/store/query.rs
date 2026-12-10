//! Listing items, newest first, and counting them.
use rusqlite::{OptionalExtension, ToSql, params_from_iter};
use uuid::Uuid;

use super::{COLUMNS, Library, MAX_LIMIT, item, limit};
use crate::{Counts, Filter, Host, Item, Kind, Listing, Result};

/// A link is one row however often it was sent: the newest, with a count.
const ONE_PER_LINK: &str = "CASE kind WHEN 'link' THEN url ELSE id END";

impl Library {
    /// The items matching `filter`, newest first, at most `count`.
    pub fn list(&self, filter: &Filter, count: usize) -> Result<Vec<Item>> {
        let (matching, mut values) = matching(filter, true);
        let mut page = String::new();
        if let Some((at, id)) = filter.before {
            values.push(Box::new(at));
            values.push(Box::new(id.to_string()));
            page = format!(
                "WHERE (at, id) < (?{}, ?{})",
                values.len() - 1,
                values.len()
            );
        }
        values.push(Box::new(limit(count.min(MAX_LIMIT))));
        // With one max() in the query, SQLite takes the other columns from
        // the row that holds it.
        let mut statement = self.connection.prepare(&format!(
            "WITH found AS (SELECT *, count(*) AS shared, max(at) FROM items \
             WHERE {matching} GROUP BY {ONE_PER_LINK}) \
             SELECT {COLUMNS}, shared FROM found {page} ORDER BY at DESC, id DESC LIMIT ?{}",
            values.len()
        ))?;
        let rows = statement.query_map(params_from_iter(values), |row| {
            Ok(Item {
                shared: row.get(23)?,
                ..item(row)?
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// A page of at most `count` items with everything a client draws
    /// around it.
    pub fn listing(&self, filter: &Filter, count: usize) -> Result<Listing> {
        let count = count.clamp(1, MAX_LIMIT);
        let items = self.list(filter, count)?;
        let more = match items.last().filter(|_| items.len() == count) {
            Some(last) => {
                let after = Filter {
                    before: Some((last.at, last.id)),
                    ..filter.clone()
                };
                !self.list(&after, 1)?.is_empty()
            }
            None => false,
        };
        Ok(Listing {
            items,
            more,
            counts: self.counts(filter)?,
            hosts: self.hosts()?,
            here: self.here()?,
            repositories: self.repositories()?,
            stored: self.stored()?,
        })
    }

    /// How many items of each kind match `filter`, whichever kind it asks.
    pub fn counts(&self, filter: &Filter) -> Result<Counts> {
        let (matching, values) = matching(filter, false);
        let mut statement = self.connection.prepare(&format!(
            "SELECT kind, count(DISTINCT {ONE_PER_LINK}) FROM items WHERE {matching} GROUP BY kind"
        ))?;
        let mut counts = Counts::default();
        let mut rows = statement.query(params_from_iter(values))?;
        while let Some(row) = rows.next()? {
            let count = row.get(1)?;
            match Kind::parse(&row.get::<_, String>(0)?) {
                Some(Kind::Media) => counts.media = count,
                Some(Kind::Mockup) => counts.mockup = count,
                Some(Kind::File) => counts.file = count,
                Some(Kind::Link) => counts.link = count,
                None => {}
            }
        }
        Ok(counts)
    }

    pub fn get(&self, id: Uuid) -> Result<Option<Item>> {
        Ok(self
            .connection
            .query_row(
                &format!("SELECT {COLUMNS} FROM items WHERE id = ?1"),
                [id.to_string()],
                item,
            )
            .optional()?)
    }

    /// An item's preview, a JPEG.
    pub fn thumb(&self, id: Uuid) -> Result<Option<Vec<u8>>> {
        Ok(self
            .connection
            .query_row(
                "SELECT jpeg FROM thumbs WHERE id = ?1",
                [id.to_string()],
                |row| row.get(0),
            )
            .optional()?)
    }

    /// The computers items came from, by name, each under its newest label.
    pub fn hosts(&self) -> Result<Vec<Host>> {
        let mut statement = self.connection.prepare(
            "SELECT host, host_label, max(at) FROM items GROUP BY host \
             ORDER BY host_label COLLATE NOCASE, host",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(Host {
                id: row.get(0)?,
                label: row.get(1)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// This computer, as its newest own item names it.
    pub fn here(&self) -> Result<Option<Host>> {
        Ok(self
            .connection
            .query_row(
                "SELECT host, host_label FROM items WHERE own = 1 ORDER BY at DESC LIMIT 1",
                [],
                |row| {
                    Ok(Host {
                        id: row.get(0)?,
                        label: row.get(1)?,
                    })
                },
            )
            .optional()?)
    }

    pub fn repositories(&self) -> Result<Vec<String>> {
        let mut statement = self.connection.prepare(
            "SELECT DISTINCT repository FROM items WHERE repository IS NOT NULL \
             ORDER BY repository COLLATE NOCASE",
        )?;
        let rows = statement.query_map([], |row| row.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

type Values = Vec<Box<dyn ToSql>>;

/// The condition `filter` is, with its values; its kind only when `kind`.
fn matching(filter: &Filter, kind: bool) -> (String, Values) {
    let mut conditions = vec!["1".to_owned()];
    let mut values: Values = Vec::new();
    let equals = [
        (
            "kind",
            filter
                .kind
                .filter(|_| kind)
                .map(|kind| kind.name().to_owned()),
        ),
        (
            "author",
            filter.author.map(|author| author.name().to_owned()),
        ),
        ("host", filter.host.clone()),
        ("repository", filter.repository.clone()),
        ("session", filter.session.clone()),
    ];
    for (column, value) in equals {
        if let Some(value) = value {
            values.push(Box::new(value));
            conditions.push(format!("{column} = ?{}", values.len()));
        }
    }
    for word in filter.query.split_whitespace().take(8) {
        let escaped = word
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_");
        values.push(Box::new(format!("%{escaped}%")));
        conditions.push(format!(
            "(ifnull(title, '') || ' ' || ifnull(detail, '') || ' ' || ifnull(name, '') || ' ' || \
             ifnull(url, '') || ' ' || chat || ' ' || host_label || ' ' || agent || ' ' || \
             ifnull(repository, '')) LIKE ?{} ESCAPE '\\'",
            values.len()
        ));
    }
    (conditions.join(" AND "), values)
}
