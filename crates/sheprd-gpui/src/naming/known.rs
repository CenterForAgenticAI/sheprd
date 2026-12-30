//! What is remembered of spaces' names across restarts: the names agents
//! gave, which another may replace, and the spaces the person named
//! themselves and refused an agent's title for. No other is offered for
//! those, in any window.

use crate::{browser::Scope, state_file};
use gpui::{App, Global};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

const FILE: &str = "space-names.json";
/// Spaces remembered in each list; the oldest go first beyond this.
const MAX_SPACES: usize = 512;
/// Bytes in each saved field. A space with a longer one is not kept.
const MAX_FIELD_BYTES: usize = 1024;
/// Room for the most spaces kept: JSON escapes at most make a byte six.
const MAX_FILE_BYTES: u64 = (2 * MAX_SPACES * (3 * 6 * MAX_FIELD_BYTES + 64) + 64) as u64;

/// A space as it is known across restarts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct KnownSpace {
    pub(super) scope: Scope,
    pub(super) id: String,
    /// The name an agent gave it. For a refusal, the name of a Herdr 1
    /// space, whose ID another may have after its daemon restarts, and
    /// `None` for a space the app keeps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) label: Option<String>,
}

impl KnownSpace {
    fn valid(&self) -> bool {
        [self.scope.as_str(), &self.id]
            .into_iter()
            .chain(self.label.as_deref())
            .all(|field| field.len() <= MAX_FIELD_BYTES)
    }

    fn same_space(&self, other: &Self) -> bool {
        self.scope == other.scope && self.id == other.id
    }
}

/// Which list a space is on.
#[derive(Clone, Copy, Debug)]
pub(super) enum List {
    /// An agent gave it the name it holds.
    Titled,
    /// Its person refused an agent's title.
    Refused,
}

/// Both lists, oldest first.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    refused: Vec<KnownSpace>,
    titled: Vec<KnownSpace>,
}

impl Saved {
    fn list(&self, list: List) -> &Vec<KnownSpace> {
        match list {
            List::Titled => &self.titled,
            List::Refused => &self.refused,
        }
    }

    fn list_mut(&mut self, list: List) -> &mut Vec<KnownSpace> {
        match list {
            List::Titled => &mut self.titled,
            List::Refused => &mut self.refused,
        }
    }
}

fn parse(bytes: &[u8]) -> crate::Result<Saved> {
    let mut saved = serde_json::from_slice::<Saved>(bytes)?;
    for spaces in [&mut saved.refused, &mut saved.titled] {
        spaces.retain(KnownSpace::valid);
        let extra = spaces.len().saturating_sub(MAX_SPACES);
        spaces.drain(..extra);
    }
    Ok(saved)
}

#[derive(Default)]
pub(crate) struct KnownNames {
    saved: Saved,
    writer: Option<state_file::Writer<Saved>>,
    quitting: bool,
}

impl Global for KnownNames {}

impl KnownNames {
    /// Called before starting GPUI. A missing or damaged file remembers
    /// nothing.
    pub(crate) fn load() -> Self {
        Self::at(crate::preferences::state_dir().map(|dir| dir.join(FILE)))
    }

    fn at(path: Option<PathBuf>) -> Self {
        let saved = path
            .as_deref()
            .map(|path| {
                state_file::read(path, MAX_FILE_BYTES)
                    .and_then(|bytes| bytes.as_deref().map_or(Ok(Saved::default()), parse))
            })
            .transpose()
            .unwrap_or_else(|error| {
                tracing::warn!(%error, "Cannot restore who named the spaces");
                None
            })
            .unwrap_or_default();
        let writer = path.and_then(|path| {
            state_file::Writer::start("space-names", path)
                .inspect_err(|error| {
                    tracing::warn!(%error, "Cannot start the space names worker");
                })
                .ok()
        });
        Self {
            saved,
            writer,
            quitting: false,
        }
    }

    pub(crate) fn install(self, cx: &mut App) {
        cx.set_global(self);
        cx.on_app_quit(|cx| {
            let names = cx.global_mut::<Self>();
            names.quitting = true;
            let writer = names.writer.take();
            cx.background_executor().spawn(async move {
                if let Some(writer) = writer {
                    writer.finish();
                }
            })
        })
        .detach();
    }

    /// The spaces whose person refused an agent's title.
    pub(super) fn refused(&self) -> &[KnownSpace] {
        &self.saved.refused
    }

    pub(super) fn holds(list: List, space: &KnownSpace, cx: &App) -> bool {
        cx.try_global::<Self>()
            .is_some_and(|names| names.saved.list(list).contains(space))
    }

    /// Remembers `space`, under the name it has now, creating an unsaved
    /// store for fixtures that never installed one.
    pub(super) fn record(list: List, space: KnownSpace, cx: &mut App) {
        if !Self::holds(list, &space, cx) {
            cx.default_global::<Self>().add(list, space);
        }
    }

    /// Drops what `list` holds of `space`, whatever it is called.
    pub(super) fn forget(list: List, space: &KnownSpace, cx: &mut App) {
        let known = cx
            .try_global::<Self>()
            .is_some_and(|names| names.saved.list(list).iter().any(|k| k.same_space(space)));
        if known {
            let names = cx.global_mut::<Self>();
            let spaces = names.saved.list_mut(list);
            spaces.retain(|known| !known.same_space(space));
            names.save();
        }
    }

    fn add(&mut self, list: List, space: KnownSpace) {
        if !space.valid() {
            return;
        }
        let spaces = self.saved.list_mut(list);
        spaces.retain(|known| !known.same_space(&space));
        if spaces.len() >= MAX_SPACES {
            spaces.remove(0);
        }
        spaces.push(space);
        self.save();
    }

    fn save(&self) {
        if self.quitting {
            return;
        }
        if let Some(writer) = &self.writer {
            writer.save(self.saved.clone());
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn herdr(id: &str, label: &str) -> KnownSpace {
        KnownSpace {
            scope: serde_json::from_str("\"local\"").unwrap(),
            id: id.into(),
            label: Some(label.into()),
        }
    }

    #[test]
    fn names_outlive_a_restart_as_last_seen() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        let mut names = KnownNames::at(Some(path.clone()));
        names.add(List::Refused, herdr("w1", "Mine"));
        names.add(List::Refused, herdr("w2", "Other"));
        names.add(List::Refused, herdr("w1", "Renamed"));
        names.add(List::Titled, herdr("w1", "Fix login"));
        names.writer.take().unwrap().finish();
        let again = KnownNames::at(Some(path)).saved;
        assert_eq!(
            again.refused,
            [herdr("w2", "Other"), herdr("w1", "Renamed")]
        );
        assert_eq!(again.titled, [herdr("w1", "Fix login")]);
    }

    #[test]
    fn the_oldest_goes_first_and_a_damaged_file_holds_nothing() {
        let mut names = KnownNames::default();
        for index in 0..=MAX_SPACES {
            names.add(List::Refused, herdr(&format!("w{index}"), "Mine"));
        }
        assert_eq!(names.saved.refused.len(), MAX_SPACES);
        assert_eq!(names.saved.refused[0].id, "w1");

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        std::fs::write(&path, "{").unwrap();
        assert_eq!(KnownNames::at(Some(path)).saved, Saved::default());
    }
}
