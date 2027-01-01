//! The `updates` case: a watched pull request's news and a worker's report,
//! which woke the agent after the person's own turn. `updates-open` opens
//! the run of passing checks. `updates-closed` has the person close and
//! delete what the agent started. `updates-running` has the last one's turn
//! still going.

use sheprd_chat_protocol::{
    Automatic, Entry, EntryId, EntryKind, Status, Transcript, Turn, TurnEnd, TurnSummary,
};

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

/// Leaves the last update's turn running, its reply the last thing said.
pub(super) fn run(transcript: &mut Transcript) {
    transcript.entries.pop();
    transcript.status = Status::Working;
    transcript.turn = Some(Turn {
        started_ms: crate::chat::now_ms().saturating_sub(12_000),
        automated: false,
        answered: false,
    });
}

/// The words the chat program writes for each (`session/briefs/children.rs`).
pub(super) fn closed() -> Vec<Entry> {
    let news = |words: &str| format!("{}\n\n{words}", Automatic::Workers.header());
    let turns = [
        (
            "Fix the relay and the parser in two worktrees, each with its own agent.".to_owned(), // i18n: data
            "Both are under way. I'll review each one as it finishes.", // i18n: data
        ),
        (
            news(
                "Worker \"Fix the relay\" (pane w1:p2) was closed and its folder deleted. It had not reported its task finished. The folder was /code/website-fix-relay. Do not start it again unless the person asks.", // i18n: data
            ),
            "You closed the relay agent and deleted its worktree, so I'll leave the relay alone.", // i18n: data
        ),
        (
            news(
                "Worktree \"fix/parser\" had its space closed. Its folder is still there: /code/website-fix-parser. Do not open it again unless the person asks.", // i18n: data
            ),
            "The parser branch is still on disk. I'll review it from there.", // i18n: data
        ),
        (
            news(
                "Worktree \"fix/parser\" was deleted. This chat created it at /code/website-fix-parser. Do not create it again unless the person asks.", // i18n: data
            ),
            "The parser worktree is gone too. Nothing is left to review.", // i18n: data
        ),
    ];
    (0..)
        .zip(turns)
        .flat_map(|(at, (prompt, reply))| turn(9_100 + at * 10, &prompt, reply, at * 3, 4_000))
        .collect()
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
                model: None,
                duration_ms,
                ended_ms: Some(START_MS + minutes * 60_000),
                end: TurnEnd::Done,
                patch: None,
                tokens: None,
            }),
        ),
    ]
}
