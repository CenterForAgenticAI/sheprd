//! What `bd` says when it refuses a claim, as `bd` 1.3 words it, and when
//! its Dolt server is not running.
use crate::beads::claim::holder;

#[test]
fn a_refused_claim_names_who_holds_the_bead() {
    let stderr = "Error updating tt-1: issue already claimed by Ada Lovelace\n\
                  {\"error\":\"1 of 1 issues failed to update\"}\n";
    assert_eq!(holder(stderr), Some(Some("Ada Lovelace".to_owned())));
}

#[test]
fn an_assigned_bead_names_its_assignee() {
    let stderr = "Error updating tt-1: issue already claimed: already assigned to \"carol\" \
                  — coordinate with the holder\n";
    assert_eq!(holder(stderr), Some(Some("carol".to_owned())));
}

#[test]
fn a_claim_refused_without_a_name_is_still_held() {
    assert_eq!(holder("issue already claimed\n"), Some(None));
}

#[test]
fn other_failures_are_not_a_conflict() {
    assert_eq!(holder("issue not claimable: status closed\n"), None);
    assert_eq!(holder(""), None);
}

#[test]
fn a_stopped_dolt_server_is_told_from_other_failures() {
    let failed = |stderr: &str| crate::Error::Script {
        operation: "Reading Beads",
        source: sheprd_client::Error::ScriptExit {
            status: std::process::ExitStatus::default(),
            stderr: stderr.into(),
        },
    };
    let down = "Error: failed to open database: Dolt server unreachable at 127.0.0.1:50548: \
                connect: connection refused\n\nThe Dolt server may not be running. Try:\n  \
                bd dolt start\n";
    assert!(crate::beads::dolt_down(&failed(down)));
    assert!(!crate::beads::dolt_down(&failed("permission denied")));
    assert!(!crate::beads::dolt_down(&crate::Error::BeadsMissing));
}
