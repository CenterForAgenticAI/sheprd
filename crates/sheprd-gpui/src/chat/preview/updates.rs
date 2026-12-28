//! The `updates` case: a watched pull request's news and a worker's report,
//! which woke the agent after the person's own turn. `updates-open` opens
//! the run of passing checks.

use sheprd_chat_protocol::{Automatic, Entry, EntryId, EntryKind, TurnEnd, TurnSummary};

/// The update the run of passing checks folds into, an id no other case has.
pub(super) const RUN: EntryId = EntryId(9_050);
/// When the person's turn ended.
const START_MS: u64 = 1_798_422_060_000;

pub(super) fn entries() -> Vec<Entry> {
    let pull = |item: &str| {
        format!(
            "{}\n\nacme/website#7 (https://github.com/acme/website/pull/7):\n- {item}\n\nLook closer with `gh pr checks`.", // i18n: data
            Automatic::PullRequests.header()
        )
    };
    let worker = format!(
        "{}\n\nWorker \"Fix the parser\" (pane w1:p2) finished. Its last reply:\n\n> Done.", // i18n: data
        Automatic::Workers.header()
    );
    let mut entries = turn(
        9_000,
        "Make the landing page copy shorter and friendlier, then open a pull request.", // i18n: data
        "Opened **#7** with the shorter copy. I'm watching its checks.", // i18n: data
        0,
        95_000,
    );
    let replies = [
        "One check passed. Five are still running.", // i18n: data
        "Another passed, with no failures.",         // i18n: data
        "Three of the checks are done now.",         // i18n: data
        "Four done. Lint is still running.",         // i18n: data
        "One more check passed, with no failures. The rest of CI is still running.", // i18n: data
    ];
    for (at, reply) in (1..).zip(replies) {
        entries.extend(turn(
            9_000 + at * 10,
            &pull("A check passed."), // i18n: data
            reply,
            at * 2,
            1_000,
        ));
    }
    entries.extend(turn(
        9_060,
        &pull("A check failed. Log: https://github.com/acme/website/actions/runs/1"), // i18n: data
        "The lint job failed on an unused import. I removed it and pushed the fix.",  // i18n: data
        16,
        41_000,
    ));
    entries.extend(turn(
        9_070,
        &worker,
        "The parser agent is done. I'm reviewing its changes now.", // i18n: data
        22,
        1_000,
    ));
    entries
}

fn turn(id: u64, prompt: &str, reply: &str, minutes: u64, duration_ms: u64) -> Vec<Entry> {
    let entry = |at, kind| Entry {
        id: EntryId(id + at),
        kind,
    };
    vec![
        entry(
            0,
            EntryKind::User {
                guest: None,
                text: prompt.into(),
                files: 0,
                note: None,
            },
        ),
        entry(1, EntryKind::Agent { text: reply.into() }),
        entry(
            2,
            EntryKind::Turn(TurnSummary {
                duration_ms,
                ended_ms: Some(START_MS + minutes * 60_000),
                end: TurnEnd::Done,
                patch: None,
                tokens: None,
            }),
        ),
    ]
}
