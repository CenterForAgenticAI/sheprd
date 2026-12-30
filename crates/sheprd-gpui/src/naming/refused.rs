//! The spaces the person named themselves and refused an agent's title for.
//! No other is offered for them, in any window, now or after a restart.

use crate::{browser::Scope, state_file};
use gpui::{App, Global};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

const FILE: &str = "space-titles-refused.json";
/// Spaces remembered; the oldest go first beyond this.
const MAX_SPACES: usize = 512;
/// Bytes in each saved field. A space with a longer one is not kept.
const MAX_FIELD_BYTES: usize = 1024;
/// Room for the most spaces kept: JSON escapes at most make a byte six.
const MAX_FILE_BYTES: u64 = (MAX_SPACES * (3 * 6 * MAX_FIELD_BYTES + 64) + 64) as u64;

/// A space as it is known across restarts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Refusal {
    pub(super) scope: Scope,
    pub(super) id: String,
    /// The name of a Herdr 1 space, whose ID another may have after its
    /// daemon restarts; `None` for a space the app keeps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) label: Option<String>,
}

impl Refusal {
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

#[derive(Clone, Default, Serialize, Deserialize)]
struct Saved {
    /// Oldest first.
    spaces: Vec<Refusal>,
}

fn parse(bytes: &[u8]) -> crate::Result<Vec<Refusal>> {
    let mut spaces = serde_json::from_slice::<Saved>(bytes)?.spaces;
    spaces.retain(Refusal::valid);
    let extra = spaces.len().saturating_sub(MAX_SPACES);
    spaces.drain(..extra);
    Ok(spaces)
}

#[derive(Default)]
pub(crate) struct Refused {
    spaces: Vec<Refusal>,
    writer: Option<state_file::Writer<Saved>>,
    quitting: bool,
}

impl Global for Refused {}

impl Refused {
    /// Called before starting GPUI. A missing or damaged file remembers
    /// nothing.
    pub(crate) fn load() -> Self {
        Self::at(crate::preferences::state_dir().map(|dir| dir.join(FILE)))
    }

    fn at(path: Option<PathBuf>) -> Self {
        let spaces = path
            .as_deref()
            .map(|path| {
                state_file::read(path, MAX_FILE_BYTES)
                    .and_then(|bytes| bytes.as_deref().map_or(Ok(Vec::new()), parse))
            })
            .transpose()
            .unwrap_or_else(|error| {
                tracing::warn!(%error, "Cannot restore the refused space titles");
                None
            })
            .unwrap_or_default();
        let writer = path.and_then(|path| {
            state_file::Writer::start("space-titles-refused", path)
                .inspect_err(|error| {
                    tracing::warn!(%error, "Cannot start the refused space titles worker");
                })
                .ok()
        });
        Self {
            spaces,
            writer,
            quitting: false,
        }
    }

    pub(crate) fn install(self, cx: &mut App) {
        cx.set_global(self);
        cx.on_app_quit(|cx| {
            let refused = cx.global_mut::<Self>();
            refused.quitting = true;
            let writer = refused.writer.take();
            cx.background_executor().spawn(async move {
                if let Some(writer) = writer {
                    writer.finish();
                }
            })
        })
        .detach();
    }

    pub(super) fn holds(space: &Refusal, cx: &App) -> bool {
        cx.try_global::<Self>()
            .is_some_and(|refused| refused.spaces.contains(space))
    }

    /// Remembers `space`, under the name it has now, creating an unsaved
    /// store for fixtures that never installed one.
    pub(super) fn record(space: Refusal, cx: &mut App) {
        if !Self::holds(&space, cx) {
            cx.default_global::<Self>().add(space);
        }
    }

    fn add(&mut self, space: Refusal) {
        if !space.valid() {
            return;
        }
        self.spaces.retain(|known| !known.same_space(&space));
        if self.spaces.len() >= MAX_SPACES {
            self.spaces.remove(0);
        }
        self.spaces.push(space);
        if self.quitting {
            return;
        }
        if let Some(writer) = &self.writer {
            writer.save(Saved {
                spaces: self.spaces.clone(),
            });
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn herdr(id: &str, label: &str) -> Refusal {
        Refusal {
            scope: serde_json::from_str("\"local\"").unwrap(),
            id: id.into(),
            label: Some(label.into()),
        }
    }

    #[test]
    fn a_refusal_outlives_a_restart_under_the_name_last_seen() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        let mut refused = Refused::at(Some(path.clone()));
        refused.add(herdr("w1", "Mine"));
        refused.add(herdr("w2", "Other"));
        refused.add(herdr("w1", "Renamed"));
        refused.writer.take().unwrap().finish();
        let again = Refused::at(Some(path));
        assert_eq!(again.spaces, [herdr("w2", "Other"), herdr("w1", "Renamed")]);
    }

    #[test]
    fn the_oldest_goes_first_and_a_damaged_file_holds_nothing() {
        let mut refused = Refused::default();
        for index in 0..=MAX_SPACES {
            refused.add(herdr(&format!("w{index}"), "Mine"));
        }
        assert_eq!(refused.spaces.len(), MAX_SPACES);
        assert_eq!(refused.spaces[0].id, "w1");

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        std::fs::write(&path, "{").unwrap();
        assert!(Refused::at(Some(path)).spaces.is_empty());
    }
}
