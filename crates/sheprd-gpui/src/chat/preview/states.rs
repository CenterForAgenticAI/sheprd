//! The `state-*` cases: a chat at each point the header and the working row
//! tell apart. `state-waiting` is a turn stopped on a permission request; the
//! others are an idle agent after a turn that ended one way or another;
//! `state-next` ends with three `::next` suggestions; `state-next-shortcut`
//! suggests a sample text shortcut first, shown by its title;
//! `state-question` ends with a question, which offers Yes; `state-handoff`
//! is a stopped turn after which another agent took over the conversation;
//! `state-timer` is a turn with 42 minutes left on the chat's time limit,
//! `state-timer-last` one in its last minute,
//! `state-timer-pick` the times to choose from, and `state-timer-up` a chat Sheprd stopped at the end of one.

use sheprd_chat_protocol::time_limit::TimeLimit;
use sheprd_chat_protocol::{
    Agent, Entry, EntryId, EntryKind, HandedOver, NoticeLevel, Permission, PermissionId,
    PermissionKind, PermissionOption, SlashCommand, Status, Tokens, Transcript, Turn, TurnEnd,
    TurnSummary,
};

fn ended(end: TurnEnd, ended_ms: u64) -> Entry {
    Entry {
        id: EntryId(3),
        kind: EntryKind::Turn(TurnSummary {
            model: None,
            patch: None,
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
    if case.starts_with("state-timer") {
        transcript.commands.push(SlashCommand {
            name: "timer".into(),
            description: String::new(),
            hint: None,
        });
    }
    if matches!(case, "state-timer" | "state-timer-last" | "state-timer-up") {
        let reached = case == "state-timer-up";
        transcript.time_limit = Some(TimeLimit {
            ends_ms: if reached {
                now_ms.saturating_sub(60_000)
            } else {
                now_ms.saturating_add(if case == "state-timer-last" {
                    48_000
                } else {
                    42 * 60_000
                })
            },
            reached,
        });
        if reached {
            transcript.status = Status::Exited {
                message: "Time is up".into(), // i18n: data
                restarts: true,
            };
            transcript
                .entries
                .push(ended(TurnEnd::Cancelled, now_ms.saturating_sub(60_000)));
        } else {
            transcript.status = Status::Working;
            transcript.turn = Some(Turn {
                started_ms: now_ms.saturating_sub(18 * 60_000),
                automated: false,
                answered: false,
            });
        }
        return;
    }
    let end = match case {
        "state-completed"
        | "state-next"
        | "state-next-shortcut"
        | "state-question"
        | "state-timer-pick" => TurnEnd::Done,
        "state-failed" => TurnEnd::Failed,
        "state-stopped" | "state-handoff" => TurnEnd::Cancelled,
        _ => {
            transcript.status = Status::Working;
            transcript.turn = Some(Turn {
                started_ms: now_ms.saturating_sub(12_000),
                automated: false,
                answered: false,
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
    if case == "state-handoff" {
        transcript.agent = "Claude".into(); // i18n: data
        transcript.entries.push(Entry {
            id: EntryId(4),
            kind: EntryKind::Notice {
                answers: Vec::new(),
                details: None,
                level: NoticeLevel::Info,
                text: "Switched to Claude.".into(), // i18n: data
            },
        });
        transcript.entries.push(Entry {
            id: EntryId(5),
            kind: EntryKind::Handoff(HandedOver {
                once: None,
                from: Some(Agent::Codex),
                kept: 2,
                omitted: 0,
                resumed: false,
                to: Agent::Claude,
            }),
        });
    }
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
