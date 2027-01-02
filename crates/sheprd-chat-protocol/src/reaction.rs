//! Reactions are part of the conversation. A person's agreement is a real
//! prompt. An agent can acknowledge a prompt without starting another turn.

use crate::{Automatic, Entry, EntryId, EntryKind, Relayed, Status, Transcript, TurnEnd};
use std::collections::HashMap;

/// Sent through the normal prompt channel, never as a permission response.
pub const AGREE: &str = "👍 I agree. Proceed with the proposed next step.";

/// Only a standalone opening line is markup. Keep examples in code, unknown
/// reactions and anything the person typed verbatim.
pub fn split(text: &str) -> (Option<&'static str>, &str) {
    let Some(text_after) = text.strip_prefix("::react ") else {
        return (None, text);
    };
    let (line, rest) = text_after.split_once('\n').unwrap_or((text_after, ""));
    let emoji = match line.trim_end() {
        "👀" => "👀",
        "👍" => "👍",
        "❤️" | "❤" => "❤️",
        "🎉" => "🎉",
        _ => return (None, text),
    };
    (Some(emoji), rest)
}

#[derive(Default)]
pub struct Reactions {
    badges: HashMap<EntryId, &'static str>,
}

impl Reactions {
    pub fn badge(&self, id: EntryId) -> Option<&'static str> {
        self.badges.get(&id).copied()
    }

    /// Replay by entry order so history loads and streaming replacements
    /// produce the same badges as live replies.
    pub fn sync(&mut self, entries: &[Entry]) -> Vec<EntryId> {
        let mut badges = HashMap::new();
        let mut prompt = None;
        for (index, entry) in entries.iter().enumerate() {
            match &entry.kind {
                EntryKind::User {
                    text, guest, files, ..
                } => {
                    prompt = guest.is_none().then_some((entry.id, text));
                    if guest.is_none()
                        && *files == 0
                        && text == AGREE
                        && let Some(reply) = completed_reply(&entries[..index])
                    {
                        badges.insert(reply, "👍");
                    }
                }
                EntryKind::Turn(_) | EntryKind::Handoff(_) => prompt = None,
                EntryKind::Agent { text } => {
                    if let Some((id, original)) = prompt
                        && let (Some(emoji), _) = split(text)
                        && Relayed::of(original).is_none()
                        && Automatic::of(original).is_none()
                    {
                        badges.insert(id, emoji);
                    }
                }
                _ => {}
            }
        }
        let changed = badges
            .keys()
            .filter(|id| self.badges.get(*id) != badges.get(*id))
            .chain(self.badges.keys().filter(|id| !badges.contains_key(id)))
            .copied()
            .collect();
        self.badges = badges;
        changed
    }
}

/// Agreement has no quoted context, so it only makes sense for the
/// unanswered reply of a successfully completed turn.
pub fn latest(t: &Transcript) -> Option<EntryId> {
    if t.status != Status::Idle
        || t.turn.is_some()
        || t.read_only
        || !t.permissions.is_empty()
        || !t.queued.is_empty()
        || t.auth.is_some()
    {
        return None;
    }
    completed_reply(&t.entries)
}

// Replay an agreement against exactly the reply that could offer it live.
fn completed_reply(entries: &[Entry]) -> Option<EntryId> {
    let mut entries = entries.iter().rev();
    let end = entries.find(|entry| !matches!(entry.kind, EntryKind::Notice { .. }))?;
    if !matches!(&end.kind, EntryKind::Turn(summary) if summary.end == TurnEnd::Done) {
        return None;
    }
    for entry in entries {
        match &entry.kind {
            EntryKind::Agent { text } => {
                return (!split(text).1.trim().is_empty()).then_some(entry.id);
            }
            EntryKind::Turn(_) | EntryKind::User { .. } | EntryKind::Handoff(_) => return None,
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use crate::reaction::{Reactions, latest, split};
    use crate::{Entry, EntryId, EntryKind, Status, Transcript, TurnEnd, TurnSummary};

    fn user(id: u64) -> Entry {
        Entry {
            id: EntryId(id),
            kind: EntryKind::User {
                text: "check this".into(),
                files: 0,
                note: None,
                guest: None,
            },
        }
    }

    fn reply(id: u64, text: &str) -> Entry {
        Entry {
            id: EntryId(id),
            kind: EntryKind::Agent { text: text.into() },
        }
    }

    fn end(id: u64, end: TurnEnd) -> Entry {
        Entry {
            id: EntryId(id),
            kind: EntryKind::Turn(TurnSummary {
                duration_ms: 0,
                ended_ms: None,
                end,
                model: None,
                patch: None,
                tokens: None,
            }),
        }
    }

    #[test]
    fn reactions_only_consume_supported_opening_lines() {
        assert_eq!(split("::react 👀\r\nChecking."), (Some("👀"), "Checking."));
        assert_eq!(split("::react ❤️"), (Some("❤️"), ""));
        for text in [
            "::react 👍 ok",
            "::react 🔥",
            "example\n::react 👍",
            "```\n::react 👀\n```",
        ] {
            assert_eq!(split(text), (None, text));
        }
    }

    #[test]
    fn reactions_follow_the_prompt_and_replay_after_streaming() {
        let mut state = Reactions::default();
        let mut entries = vec![user(1), reply(2, "::react 👀")];
        assert_eq!(state.sync(&entries), [EntryId(1)]);
        assert_eq!(state.badge(EntryId(1)), Some("👀"));
        entries.extend([
            reply(3, "::react 👍\nAgreed."),
            end(4, TurnEnd::Done),
            reply(5, "::react ❤️"),
            user(6),
            reply(7, "::react 🎉"),
        ]);
        let mut changed = state.sync(&entries);
        changed.sort();
        assert_eq!(changed, [EntryId(1), EntryId(6)]);
        assert_eq!(state.badge(EntryId(1)), Some("👍"));
        assert_eq!(state.badge(EntryId(6)), Some("🎉"));
        let mut replay = Reactions::default();
        replay.sync(&entries);
        assert_eq!(state.badges, replay.badges);
        entries[6] = reply(7, "::react 🎉 example");
        assert_eq!(state.sync(&entries), [EntryId(6)]);
        assert_eq!(state.badge(EntryId(6)), None);
    }

    #[test]
    fn relayed_prompts_do_not_receive_personal_reactions() {
        for from in crate::Relayed::ALL {
            let mut relayed = user(2);
            if let EntryKind::User { text, .. } = &mut relayed.kind {
                *text = format!("{}\n\nAdd a test.", from.header());
            }
            let mut state = Reactions::default();
            assert!(
                state
                    .sync(&[user(1), relayed, reply(3, "::react 👀")])
                    .is_empty()
            );
        }
    }

    #[test]
    fn agreement_replays_on_the_completed_reply_only() {
        let agree = |id| Entry {
            id: EntryId(id),
            kind: EntryKind::User {
                text: crate::reaction::AGREE.into(),
                guest: None,
                files: 0,
                note: None,
            },
        };
        let mut entries = vec![
            user(1),
            reply(2, "::react 👀\nChecking."),
            reply(3, "Proceed?"),
            end(4, TurnEnd::Done),
            agree(5),
            reply(6, "Done."),
            end(7, TurnEnd::Cancelled),
            agree(8),
        ];
        let mut state = Reactions::default();
        state.sync(&entries);
        assert_eq!(state.badge(EntryId(1)), Some("👀"));
        assert_eq!(state.badge(EntryId(2)), None);
        assert_eq!(state.badge(EntryId(3)), Some("👍"));
        assert_eq!(state.badge(EntryId(6)), None);
        if let EntryKind::User { guest, .. } = &mut entries[4].kind {
            *guest = Some(crate::Guest::new("Taylor", "tool"));
        }
        assert_eq!(state.sync(&entries), [EntryId(3)]);
        assert_eq!(state.badge(EntryId(3)), None);
    }

    #[test]
    fn agreement_requires_an_unanswered_successful_reply() {
        let mut t = Transcript::new("Codex");
        t.status = Status::Idle;
        t.entries = vec![
            user(1),
            reply(2, "Looking"),
            reply(3, "Continue?"),
            end(4, TurnEnd::Done),
        ];
        assert_eq!(latest(&t), Some(EntryId(3)));
        t.read_only = true;
        assert_eq!(latest(&t), None);
        t.read_only = false;
        t.status = Status::Working;
        assert_eq!(latest(&t), None);
        t.status = Status::Idle;
        t.entries.push(user(5));
        assert_eq!(latest(&t), None);
        t.entries.pop();
        t.entries[3] = end(4, TurnEnd::Cancelled);
        assert_eq!(latest(&t), None);
        t.entries[3] = end(4, TurnEnd::Done);
        t.entries[2] = reply(3, "::react 👍");
        assert_eq!(latest(&t), None);
    }
}
