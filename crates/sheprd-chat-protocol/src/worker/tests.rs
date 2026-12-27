#![allow(clippy::unwrap_used)]

use super::*;
use serde_json::json;

fn read(report: serde_json::Value) -> WorkerReport {
    serde_json::from_value(report).unwrap()
}

#[test]
fn a_report_without_a_proof_or_with_one_not_known_still_reads() {
    let older = read(json!({"state": "finished", "label": "Relay", "text": "Done."}));
    assert_eq!(older.proof, None);
    let newer = read(json!({
        "state": "finished", "label": "Relay", "text": "Done.",
        "proof": {"checks": [["benchmarks", "passed"]], "edited": true, "earlier": false},
    }));
    assert_eq!((newer.proof, newer.text.as_str()), (None, "Done."));
}

#[test]
fn a_proof_reads_back_as_it_was_sent() {
    let proof = json!({"checks": [["tests", "failed"]], "edited": true, "earlier": false});
    let report = read(json!({
        "state": "finished", "label": "Relay", "text": "Done.", "proof": proof,
    }));
    assert!(report.proof.is_some());
    assert_eq!(serde_json::to_value(&report).unwrap()["proof"], proof);
}
