//! The `state-*` cases: a chat at each point the header and the working row
//! tell apart. `state-waiting` is a turn stopped on a permission request; the
//! others are an idle agent after a turn that ended one way or another;
//! `state-next` ends with three `::next` suggestions; `state-next-shortcut`
//! suggests a sample text shortcut first, shown by its title.

use sheprd_chat_protocol::{
    Entry, EntryId, EntryKind, Permission, PermissionId, PermissionKind, PermissionOption, Status,
    Tokens, Transcript, Turn, TurnEnd, TurnSummary,
};

fn ended(end: TurnEnd, ended_ms: u64) -> Entry {
    Entry {
        id: EntryId(3),
        kind: EntryKind::Turn(TurnSummary {
            duration_ms: 42_000,
            ended_ms: Some(ended_ms),
            end,
            tokens: Some(Tokens {
                input: 18_600,
                output: 450,
                ..Tokens::default()
            }),
        }),
    }
}

pub(super) fn apply(case: &str, transcript: &mut Transcript, now_ms: u64) {
    let end = match case {
        "state-completed" | "state-next" | "state-next-shortcut" => TurnEnd::Done,
        "state-failed" => TurnEnd::Failed,
        "state-stopped" => TurnEnd::Cancelled,
        _ => {
            transcript.status = Status::Working;
            transcript.turn = Some(Turn {
                started_ms: now_ms.saturating_sub(12_000),
            });
            transcript.permissions = vec![Permission {
                guest: None,
                call_id: None,
                id: PermissionId(1),
                options: vec![PermissionOption {
                    id: "allow".into(),
                    kind: PermissionKind::AllowOnce,
                    name: "Allow once".into(), // i18n: data
                }],
                question: None,
                title: "Run cargo test -p sheprd-gpui".into(), // i18n: data
            }];
            return;
        }
    };
    transcript.status = Status::Idle;
    transcript
        .entries
        .push(ended(end, now_ms.saturating_sub(61 * 60_000)));
}

/// The reply of `state-next-shortcut`, after holding a sample shortcut list
/// whose first shortcut it suggests.
pub(super) fn with_shortcut(cx: &mut gpui::App) -> String {
    use sheprd_remote_control::control::shortcuts::{TextShortcut, TextShortcuts};
    let shortcut = |id: &str, title: &str, text: &str, uses| TextShortcut {
        id: id.into(),
        title: title.into(),
        text: text.into(),
        uses,
        pinned: false,
    };
    crate::text_shortcuts::Store::hold(
        cx,
        TextShortcuts::new(
            [
                shortcut(
                    "ship",
                    "Ship it", // i18n: data
                    "Commit the work, push the branch, and open a pull request with a summary of what changed and what was verified.", // i18n: data
                    12,
                ),
                shortcut("carry-on", "Carry on", "Please continue with the plan.", 5), // i18n: data
            ],
            1,
        ),
    );
    "Tests pass: 214 of 214. Nothing is committed yet.\n::next shortcut:ship\n::next Run it 50 times to confirm".to_owned() // i18n: data
}
