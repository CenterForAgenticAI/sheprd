//! Notices the second task, made while the first chat has the window.

use crate::SheprdWindow;
use std::collections::{HashMap, hash_map::Entry};

/// The workspaces each computer had beside the first chat, by its endpoint.
#[derive(Default)]
pub(in crate::chat::home) struct Spaces(HashMap<String, Counted>);

/// One computer's workspaces, with which of its sources they came from: a
/// source that answers brings what was there all along, not a second task.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Counted {
    sources: Sources,
    spaces: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Sources {
    core: bool,
    core_answers: bool,
    herdr: bool,
}

impl Spaces {
    /// Whether `now` has a workspace the computer `id` did not have before.
    /// One seen for the first time, or with other sources, only sets what to
    /// compare with. Closing one does not make the next a second task.
    fn grew(&mut self, id: String, now: Counted) -> bool {
        match self.0.entry(id) {
            Entry::Occupied(before) if before.get().sources == now.sources => {
                now.spaces > before.get().spaces
            }
            Entry::Occupied(mut before) => {
                before.insert(now);
                false
            }
            Entry::Vacant(unseen) => {
                unseen.insert(now);
                false
            }
        }
    }
}

impl SheprdWindow {
    /// Whether a second task was made beside the first chat.
    pub(super) fn first_chat_joined(&mut self) -> bool {
        let Some(mut before) = self.chats.home.alone.take() else {
            return false;
        };
        let joined = (0..self.endpoints.len()).any(|index| {
            let sessions = self.sessions(index);
            let now = Counted {
                sources: Sources {
                    core: sessions.core.is_some(),
                    core_answers: sessions.core_answers,
                    herdr: sessions.herdr_1.is_some(),
                },
                spaces: sessions.workspaces().count(),
            };
            before.grew(self.endpoints[index].id.clone(), now)
        });
        self.chats.home.alone = Some(before);
        joined
    }
}

#[cfg(test)]
impl Spaces {
    /// As if each computer had one less, so one it has stands in for a new one.
    pub(super) fn forget_one(&mut self) {
        for counted in self.0.values_mut() {
            counted.spaces = counted.spaces.saturating_sub(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counted(core: bool, spaces: usize) -> Counted {
        let sources = Sources {
            core,
            ..Sources::default()
        };
        Counted { sources, spaces }
    }

    #[test]
    fn only_a_new_workspace_is_a_second_task() {
        let mut spaces = Spaces::default();
        let mut grew = |id: &str, now| spaces.grew(id.into(), now);
        assert!(!grew("here", counted(true, 1)), "the first chat's own");
        assert!(!grew("box", counted(false, 0)));
        assert!(!grew("box", counted(true, 3)), "it had those all along");
        assert!(!grew("here", counted(true, 0)));
        assert!(!grew("here", counted(true, 1)), "in place of the first");
        assert!(grew("here", counted(true, 2)));
        assert!(grew("box", counted(true, 4)));
    }
}
