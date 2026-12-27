//! What a worker's checks prove, in words for the agent that started it: a
//! worker saying its tests pass proves nothing, the commands it ran do.

use sheprd_chat_protocol::proof::{Check, Outcome, Proof, Verdict};

/// A sentence or two on `proof`, on one line, or `None` when no code changed.
pub(super) fn words(proof: &Proof) -> Option<String> {
    let verdict = proof.verdict();
    if verdict == Verdict::NoEdits {
        return None;
    }
    if proof.checks.is_empty() {
        return Some(
            match verdict {
                Verdict::Stale => {
                    "Sheprd saw its checks run only before its last code edit, or before a \
                     command that may have changed code, so none covers the code as it stands."
                }
                _ => "Sheprd saw it edit code and run no check since.",
            }
            .to_owned(),
        );
    }
    // In the order they ran: the proof keeps the newest first.
    let checks: Vec<String> = proof
        .checks
        .iter()
        .rev()
        .map(|(check, outcome)| format!("{} {}", name(*check), ended(*outcome)))
        .collect();
    let mut words = format!(
        "Checks Sheprd saw it run on the code as it stands: {}.",
        checks.join(", ")
    );
    if verdict != Verdict::Proven {
        words.push_str(" Do not count its work as checked, whatever its reply says.");
    }
    Some(words)
}

fn name(check: Check) -> &'static str {
    match check {
        Check::Build => "build",
        Check::Checks => "repository checks",
        Check::Lint => "lint",
        Check::Tests => "tests",
    }
}

fn ended(outcome: Outcome) -> &'static str {
    match outcome {
        Outcome::Failed => "failed",
        Outcome::Passed => "passed",
        Outcome::Running => "still running",
        Outcome::Unknown => "ran with no result shown",
    }
}
