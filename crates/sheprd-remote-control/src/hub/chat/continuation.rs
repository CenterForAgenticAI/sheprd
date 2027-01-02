//! The host needs thread identity for a reviewed move. Keep the phone
//! stream at its previous shape, including one change for every cursor.
use crate::hub::chat::{Chat, State, View, lock};
use sheprd_chat_protocol::{Change, Entry, EntryKind, Transcript, thread::ThreadId};

fn name_guest(text: &mut String, guest: Option<&sheprd_chat_protocol::Guest>) {
    // Older phones display the prefix. Newer editors also need the
    // structured identity to distinguish a guest from the owner.
    if let Some(guest) = guest {
        let prefix = format!("{}: ", guest.label());
        if !text.starts_with(&prefix) {
            text.insert_str(0, &prefix);
        }
    }
}

pub(super) fn for_phone(entry: &mut Entry) {
    if let EntryKind::User { text, guest, .. } = &mut entry.kind {
        name_guest(text, guest.as_ref());
    }
    if let EntryKind::Handoff(handoff) = &entry.kind {
        entry.kind = handoff.as_notice();
    }
}

impl State {
    pub(super) fn phone_snapshot(&mut self, transcript: &mut Transcript) {
        self.thread = transcript.thread.take();
        self.take_rail(transcript);
        self.reports_to = transcript.reports_to.take();
        for queued in &mut transcript.queued {
            name_guest(&mut queued.text, queued.guest.as_ref());
        }
        for entry in &mut transcript.entries {
            for_phone(entry)
        }
    }

    pub(super) fn phone_change(&mut self, mut change: Change) -> Change {
        match &mut change {
            Change::Thread { thread } => {
                self.thread = thread.validate().is_ok().then(|| thread.clone());
                Change::Clients {
                    count: self.transcript.clients,
                }
            }
            change if super::rail::changes_rail(change) => {
                if let Err(error) = self.rail.apply(change) {
                    tracing::warn!(%error, "a right pane change did not apply");
                }
                Change::Clients {
                    count: self.transcript.clients,
                }
            }
            Change::ReportsTo { target } => {
                self.reports_to = target.take();
                Change::Clients {
                    count: self.transcript.clients,
                }
            }
            Change::Queue { queued } => {
                for item in queued {
                    name_guest(&mut item.text, item.guest.as_ref());
                }
                change
            }
            Change::Push { entry } | Change::Replace { entry } => {
                for_phone(entry);
                change
            }
            _ => change,
        }
    }
}

impl Chat {
    pub(crate) fn thread_id(&self) -> Option<ThreadId> {
        lock(&self.state).thread.as_ref().map(|t| t.id)
    }

    /// The title its agent last gave the space it runs in.
    pub(crate) fn space_title(&self) -> Option<sheprd_chat_protocol::SpaceTitle> {
        lock(&self.state).thread.as_ref()?.space_title.clone()
    }

    /// Whether the chat known as `target` still waits for this one's report.
    /// A program that is gone sends none.
    pub(crate) fn reports_to(&self, target: &str) -> bool {
        let state = lock(&self.state);
        state.connected && state.reports_to.as_deref() == Some(target)
    }

    /// Match the recorder's session at the cursor the phone displayed.
    pub(crate) fn library_session(&self, epoch: uuid::Uuid, entry: u64) -> Option<String> {
        let state = lock(&self.state);
        if state.cursor?.epoch != epoch
            || !matches!(
                state
                    .transcript
                    .entry(sheprd_chat_protocol::EntryId(entry))?
                    .kind,
                EntryKind::Agent { .. }
            )
        {
            return None;
        }
        Some(match (&state.thread, &state.transcript.session) {
            (Some(thread), _) => thread.id.to_string(),
            (None, Some(session)) => session.id.clone(),
            (None, None) => epoch.to_string(),
        })
    }

    #[cfg(test)]
    pub(crate) fn receive_test_snapshot(&self, transcript: Transcript) {
        self.set_connected(true, &self.all);
        assert!(self.receive(
            sheprd_chat_protocol::ServerMessage::Snapshot {
                cursor: sheprd_chat_protocol::Cursor::new_epoch(),
                transcript: Box::new(transcript),
            },
            &self.all
        ));
    }

    /// Read just the fields a continuation needs at a single cursor. Keep the
    /// private thread out of the phone transcript, even during verification.
    pub(crate) fn read_continuation<T>(
        &self,
        read: impl FnOnce(bool, &Transcript, Option<&sheprd_chat_protocol::thread::Thread>) -> T,
    ) -> T {
        let state = lock(&self.state);
        read(state.connected, &state.transcript, state.thread.as_ref())
    }

    /// Read the transcript and its private thread at the same cursor.
    pub(crate) fn continuation_view(&self) -> View {
        let state = lock(&self.state);
        let mut transcript = state.transcript.clone();
        transcript.thread.clone_from(&state.thread);
        View {
            transcript,
            connected: state.connected,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::hub::chat::continuation::*;
    use sheprd_chat_protocol::{Agent, Cursor, EntryId, HandedOver, ServerMessage, thread::Thread};

    #[test]
    fn snapshots_and_live_changes_keep_guest_identity_even_with_identical_display_text() {
        let chat = Chat::dummy_for_test("core:fixture");
        let cursor = Cursor::new_epoch();
        let guest = sheprd_chat_protocol::Guest::new("Bob", "web");
        let prompt = |id, text: &str, guest| Entry {
            id: EntryId(id),
            kind: EntryKind::User {
                text: text.into(),
                files: 0,
                note: None,
                guest,
            },
        };
        let mut transcript = Transcript::new("Codex");
        transcript.entries = vec![
            prompt(1, "hello", Some(guest.clone())),
            prompt(2, "Bob via web: hello", None),
        ];
        assert!(chat.receive(
            ServerMessage::Snapshot {
                cursor,
                transcript: Box::new(transcript)
            },
            &chat.all
        ));
        assert!(chat.receive(
            ServerMessage::Change {
                cursor: Cursor { seq: 1, ..cursor },
                change: Change::Push {
                    entry: prompt(3, "hello", Some(guest.clone()))
                },
            },
            &chat.all
        ));
        let view = chat.view();
        for (index, author) in [Some(guest.clone()), None, Some(guest)]
            .into_iter()
            .enumerate()
        {
            assert_eq!(
                view.transcript.entries[index],
                prompt(index as u64 + 1, "Bob via web: hello", author)
            );
        }
    }

    #[test]
    fn a_sent_report_ends_the_wait_and_phones_are_told_nothing() {
        let chat = Chat::dummy_for_test("core:worker");
        let (_, mut events) = chat.subscribe();
        let start = Cursor::new_epoch();
        let mut transcript = Transcript::new("Codex");
        transcript.reports_to = Some("parent".into());
        assert!(chat.receive(
            ServerMessage::Snapshot {
                cursor: start,
                transcript: Box::new(transcript),
            },
            &chat.all
        ));
        assert!(!chat.reports_to("parent"), "its program is not connected");
        lock(&chat.state).connected = true;
        assert!(chat.reports_to("parent") && !chat.reports_to("other"));
        assert!(chat.receive(
            ServerMessage::Change {
                cursor: Cursor { seq: 1, ..start },
                change: Change::ReportsTo { target: None },
            },
            &chat.all
        ));
        assert!(!chat.reports_to("parent"));
        assert!(matches!(events.try_recv(),
            Ok(crate::hub::chat::Event::Reset { transcript, .. }) if transcript.reports_to.is_none()));
        assert!(matches!(events.try_recv(),
            Ok(crate::hub::chat::Event::Change { change, .. }) if matches!(*change, Change::Clients { .. })));
    }

    #[test]
    fn library_session_checks_the_visible_reply_and_epoch() {
        let chat = Chat::dummy_for_test("core:fixture");
        let cursor = Cursor::new_epoch();
        let thread = Thread::new(ThreadId::random(), Agent::Codex);
        let transcript = Transcript {
            thread: Some(thread.clone()),
            entries: vec![Entry {
                id: EntryId(1),
                kind: EntryKind::Agent {
                    text: "clip".into(),
                },
            }],
            ..Default::default()
        };
        assert!(chat.receive(
            ServerMessage::Snapshot {
                cursor,
                transcript: Box::new(transcript)
            },
            &chat.all
        ));
        assert_eq!(
            chat.library_session(cursor.epoch, 1),
            Some(thread.id.to_string())
        );
        assert_eq!(chat.library_session(cursor.epoch, 2), None);
        assert_eq!(chat.library_session(Cursor::new_epoch().epoch, 1), None);
    }

    #[test]
    fn continuation_keeps_identity_on_host_without_sending_new_variants_to_phones() {
        let chat = Chat::dummy_for_test("core:fixture");
        let thread = Thread::new(ThreadId::random(), Agent::Codex);
        let mut cursor = Cursor::new_epoch();
        let entry = Entry {
            id: EntryId(1),
            kind: EntryKind::Handoff(HandedOver {
                once: None,
                from: None,
                kept: 1,
                omitted: 0,
                resumed: false,
                to: Agent::Codex,
            }),
        };
        let transcript = Transcript {
            thread: Some(thread.clone()),
            entries: vec![entry.clone()],
            ..Default::default()
        };
        assert!(chat.receive(
            ServerMessage::Snapshot {
                cursor,
                transcript: Box::new(transcript)
            },
            &chat.all
        ));
        assert_eq!(chat.thread_id(), Some(thread.id));
        assert_eq!(chat.summary().thread_id, Some(thread.id));
        assert!(chat.view().transcript.thread.is_none());
        assert!(matches!(
            chat.view().transcript.entries[0].kind,
            EntryKind::Notice { .. }
        ));
        let updated = Thread::new(ThreadId::random(), Agent::Claude);
        cursor.seq += 1;
        assert!(chat.receive(
            ServerMessage::Change {
                cursor,
                change: Change::Thread {
                    thread: updated.clone()
                }
            },
            &chat.all
        ));
        cursor.seq += 1;
        assert!(chat.receive(
            ServerMessage::Change {
                cursor,
                change: Change::Replace { entry }
            },
            &chat.all
        ));
        assert_eq!(chat.summary().thread_id, Some(updated.id));
        chat.read_continuation(|_, phone, private| {
            assert!(phone.thread.is_none());
            assert_eq!(private, Some(&updated));
        });
        assert_eq!(chat.continuation_view().transcript.thread, Some(updated));
        let (phone, position) = chat.base();
        assert_eq!(position, Some(cursor));
        assert!(phone.thread.is_none());
        assert!(matches!(phone.entries[0].kind, EntryKind::Notice { .. }));
    }
}
