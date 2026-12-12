//! Previews of pages, taken by an app that showed one: a page has no
//! picture of its own until something draws it.
use rusqlite::{TransactionBehavior, params};
use sha2::{Digest as _, Sha256};

use super::{Library, hex, keep_thumb, next, now_ms, uuid};
use crate::{Kind, Result, thumb};

/// The page items holding some bytes that have no preview yet.
const UNSHOWN: &str =
    "SELECT id, own, version FROM items WHERE kind = ?1 AND sha = ?2 AND has_thumb = 0";

impl Library {
    /// Whether a page item holding `html` waits for a preview, so a
    /// screenshot of it would be kept.
    pub fn page_unshown(&self, html: &[u8]) -> Result<bool> {
        let sha = hex(&Sha256::digest(html));
        let mut statement = self.connection.prepare(UNSHOWN)?;
        Ok(statement.exists(params![Kind::Mockup.name(), sha])?)
    }

    /// Keeps `picture`, a screenshot of the page `html` as it showed, as the
    /// preview of every page item holding those bytes that has none; how
    /// many it gave one. One sent here changes, so other computers read it.
    pub fn show_page(&mut self, html: &[u8], picture: &[u8]) -> Result<usize> {
        let sha = hex(&Sha256::digest(html));
        let ids: Vec<(uuid::Uuid, bool, i64)> = {
            let mut statement = self.connection.prepare(UNSHOWN)?;
            statement
                .query_map(params![Kind::Mockup.name(), sha], |row| {
                    Ok((uuid(row, 0)?, row.get(1)?, row.get(2)?))
                })?
                .collect::<rusqlite::Result<_>>()?
        };
        if ids.is_empty() {
            return Ok(0);
        }
        let Some(jpeg) = thumb::of_page(picture) else {
            return Ok(0);
        };
        let transaction = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        for (id, own, version) in &ids {
            let seq = next(&transaction)?;
            // Another computer's item keeps its version, so what its own
            // computer says of it later still wins.
            let version = if *own {
                now_ms().max(version.saturating_add(1))
            } else {
                *version
            };
            transaction.execute(
                "UPDATE items SET has_thumb = 1, seq = ?2, version = ?3 WHERE id = ?1",
                params![id.to_string(), seq, version],
            )?;
            keep_thumb(&transaction, *id, Some(&jpeg))?;
        }
        transaction.commit()?;
        Ok(ids.len())
    }
}
