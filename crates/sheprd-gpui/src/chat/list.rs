//! Keeping the entry list's measured rows in step with the transcript: a
//! streamed chunk remeasures one row, a new entry appends one, a truncation
//! drops rows from the front, and anything else starts the list over.

use sheprd_chat_protocol::EntryId;
use std::ops::Range;

/// One edit of the list: the rows in `range` become `count` new rows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Splice {
    pub(crate) range: Range<usize>,
    pub(crate) count: usize,
}

/// How to bring a list showing `old` to `new`, both entry ids with their
/// revisions; `None` when only a reset will do.
pub(crate) fn splices(old: &[(EntryId, u64)], new: &[(EntryId, u64)]) -> Option<Vec<Splice>> {
    let Some(&(first, _)) = new.first() else {
        return old.is_empty().then(Vec::new);
    };
    if let Some(&(old_first, _)) = old.first()
        && first < old_first
    {
        // Older entries were prepended ahead of the first row we already held.
        let prepended = new.iter().position(|(id, _)| *id == old_first)?;
        if old.len() > new.len() - prepended
            || old
                .iter()
                .zip(&new[prepended..])
                .any(|(old, new)| old.0 != new.0)
        {
            return None;
        }
        let mut splices = vec![
            Splice {
                range: 0..0,
                count: prepended,
            },
            // The old first row no longer carries the top history header.
            Splice {
                range: prepended..prepended + 1,
                count: 1,
            },
        ];
        splices.extend(
            old.iter()
                .zip(&new[prepended..])
                .enumerate()
                .skip(1)
                .filter(|(_, (old, new))| old.1 != new.1)
                .map(|(index, _)| Splice {
                    range: prepended + index..prepended + index + 1,
                    count: 1,
                }),
        );
        let tail = prepended + old.len();
        if new.len() > tail {
            splices.push(Splice {
                range: tail..tail,
                count: new.len() - tail,
            });
        }
        return Some(splices);
    }
    // Entries before the first kept one were truncated away.
    let dropped = old
        .iter()
        .position(|(id, _)| *id == first)
        .unwrap_or(old.len());
    let kept = &old[dropped..];
    if kept.len() > new.len() || kept.iter().zip(new).any(|(old, new)| old.0 != new.0) {
        return None;
    }
    let mut splices = Vec::new();
    if dropped > 0 {
        splices.push(Splice {
            range: 0..dropped,
            count: 0,
        });
    }
    splices.extend(
        kept.iter()
            .zip(new)
            .enumerate()
            .filter(|(_, (old, new))| old.1 != new.1)
            .map(|(index, _)| Splice {
                range: index..index + 1,
                count: 1,
            }),
    );
    if new.len() > kept.len() {
        splices.push(Splice {
            range: kept.len()..kept.len(),
            count: new.len() - kept.len(),
        });
    }
    Some(splices)
}
