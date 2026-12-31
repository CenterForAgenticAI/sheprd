//! Who gave a workspace the name it has, which tells who may replace it.

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Who gave a workspace its name.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NamedBy {
    /// Nobody: it is named for its folder, and a linked worktree's row shows
    /// its branch instead.
    #[default]
    Nobody,
    /// Sheprd, from the first prompt of a chat in it, until an agent titles it.
    Prompt,
    /// An agent. Another title of an agent's may replace it.
    Agent,
    /// The person, whose name only they replace. Also what a later version
    /// may say that this one does not know.
    // Serde's forward-compatible fallback must be last.
    #[serde(other)]
    Person,
}

impl NamedBy {
    /// [`Self::Person`] when they gave the name, and [`Self::Nobody`] otherwise.
    pub fn person_if(gave: bool) -> Self {
        if gave { Self::Person } else { Self::Nobody }
    }

    /// Whether the name was given, rather than taken from the folder.
    pub fn custom(self) -> bool {
        self != Self::Nobody
    }

    /// Whether the name only stands in until the workspace gets one.
    pub fn stands_in(self) -> bool {
        matches!(self, Self::Nobody | Self::Prompt)
    }
}

/// A workspace's name and who gave it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Name {
    pub label: String,
    pub by: NamedBy,
}

impl Name {
    /// Whether a workspace called `label` by `by` may still be renamed by
    /// one who saw this name. One name that stands in is as good as another.
    pub(crate) fn still(&self, label: &str, by: NamedBy) -> bool {
        (self.by.stands_in() && by.stands_in()) || (self.by == by && self.label == label)
    }
}

/// [`NamedBy`] as records hold it. `custom` is what every version reads; one
/// that does not know the others drops them, and the name then reads as the
/// person's, which only they replace.
#[derive(Serialize, Deserialize)]
struct Marks {
    custom: Option<bool>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    prompted: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    titled: bool,
}

/// The fields of a record that only marks who else than the person gave its
/// name, for an editor of the raw record.
pub(crate) const MARKS: [&str; 2] = ["prompted", "titled"];

impl Marks {
    fn named(&self, custom: bool) -> NamedBy {
        match (self.custom.unwrap_or(custom), self.titled, self.prompted) {
            (false, _, _) => NamedBy::Nobody,
            (true, true, _) => NamedBy::Agent,
            (true, false, true) => NamedBy::Prompt,
            (true, false, false) => NamedBy::Person,
        }
    }
}

pub(crate) fn write<S: Serializer>(by: &NamedBy, serializer: S) -> Result<S::Ok, S::Error> {
    Marks {
        custom: Some(by.custom()),
        prompted: *by == NamedBy::Prompt,
        titled: *by == NamedBy::Agent,
    }
    .serialize(serializer)
}

/// Reads a record of the shared document: named by nobody unless it says so.
pub(crate) fn read<'de, D: Deserializer<'de>>(deserializer: D) -> Result<NamedBy, D::Error> {
    Ok(Marks::deserialize(deserializer)?.named(false))
}

/// Reads a record of the app's own file: one that does not say is from
/// before it did, and keeps the name it has.
pub(crate) fn read_saved<'de, D: Deserializer<'de>>(deserializer: D) -> Result<NamedBy, D::Error> {
    Ok(Marks::deserialize(deserializer)?.named(true))
}
