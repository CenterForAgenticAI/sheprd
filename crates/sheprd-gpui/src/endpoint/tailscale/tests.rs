//! The check an endpoint keeps across the retries that empty its live error.

#![allow(clippy::unwrap_used)]

use super::{LiveState, PendingCheck};
use sheprd_client::{SshFailure, TailscaleCheck};

const URL: &str = "https://login.tailscale.com/a/o84652-335960037";

/// The sentence a `PermissionDenied` refusal leaves: no typed failure at all.
fn refusal_sentence() -> String {
    format!(
        "Tailscale SSH wants you to verify your identity: open {URL} to authenticate, then try again"
    )
}

fn named(url: &str) -> SshFailure {
    SshFailure::Tailscale(TailscaleCheck::from_address(url).unwrap())
}

fn state(failure: Option<SshFailure>, error: Option<String>) -> LiveState {
    let mut live = LiveState::default();
    live.ssh_failure = failure;
    live.error = error;
    live
}

#[test]
fn a_typed_failure_is_pending_at_once() {
    let mut check = PendingCheck::default();
    let live = state(Some(named(URL)), None);
    check.observe(&live, None);
    assert_eq!(
        check.pending(&live).and_then(TailscaleCheck::url),
        Some(URL)
    );
}

#[test]
fn a_sentence_is_read_when_the_transport_reports_no_failure() {
    // The transport reports `PermissionDenied`, so the address reaches the
    // window as text: a surface reading only the typed failure would never
    // offer the one thing that finishes the check.
    let mut check = PendingCheck::default();
    let live = state(None, Some(refusal_sentence()));
    check.observe(&live, None);
    assert_eq!(
        check.pending(&live).and_then(TailscaleCheck::url),
        Some(URL)
    );
}

#[test]
fn the_check_outlives_an_outage_sentence_that_does_not_name_it() {
    let mut check = PendingCheck::default();
    check.observe(&state(None, Some(refusal_sentence())), None);
    // The drop recorded its own reason while the check was still pending. It
    // says nothing about the check, so the address stays on screen.
    let retrying = LiveState::default();
    check.observe(&retrying, Some("the host stopped answering"));
    assert_eq!(
        check.pending(&retrying).and_then(TailscaleCheck::url),
        Some(URL),
        "the address is remembered, not re-read from the last attempt"
    );
}

#[test]
fn an_address_that_is_not_tailscales_is_never_remembered() {
    let mut check = PendingCheck::default();
    let live = state(
        None,
        Some("open https://example.com/a/abc to authenticate".to_owned()),
    );
    check.observe(&live, None);
    assert_eq!(check.pending(&live), None, "host text is not a link");
}

#[test]
fn a_connected_host_forgets_the_check() {
    let mut check = PendingCheck::default();
    check.observe(&state(None, Some(refusal_sentence())), None);
    check.clear();
    assert_eq!(check.pending(&LiveState::default()), None);
}

#[test]
fn another_failure_ends_the_check() {
    // A retry that comes back refused for a different reason is the answer now:
    // keeping the old check would leave the prompt up over the error the host
    // is actually reporting, and its retry.
    for failure in [SshFailure::Auth, SshFailure::Unreachable, SshFailure::Other] {
        let mut check = PendingCheck::default();
        check.observe(&state(None, Some(refusal_sentence())), None);
        assert!(check.pending(&state(None, None)).is_some());
        let answered = state(
            Some(failure.clone()),
            Some("SSH refused the connection".to_owned()),
        );
        check.observe(&answered, None);
        assert_eq!(check.pending(&answered), None, "{failure:?} ends the check");
    }
}

#[test]
fn a_retry_that_has_not_answered_yet_keeps_the_check() {
    // The retry loop replaces `live` with nothing at all before the worker says
    // anything, and that must not take the address off the screen.
    let mut check = PendingCheck::default();
    check.observe(&state(None, Some(refusal_sentence())), None);
    check.observe(&LiveState::default(), None);
    assert_eq!(
        check
            .pending(&LiveState::default())
            .and_then(TailscaleCheck::url),
        Some(URL)
    );
}

/// The user answering the check in a browser is invisible to this app, and what
/// it still holds is the same refusal that named the address. Offering it back
/// is a prompt with nothing in it that works, so the answered address is spent.
#[test]
fn an_answered_address_is_not_offered_again() {
    let mut check = PendingCheck::default();
    let refused = state(Some(named(URL)), Some(refusal_sentence()));
    check.observe(&refused, None);
    check.retire(&refused);
    let sentence = refusal_sentence();
    // The retry's own attempt says nothing yet, so the last sentence is read.
    check.observe(&LiveState::default(), Some(sentence.as_str()));
    assert_eq!(check.pending(&refused), None);
    assert_eq!(check.pending(&LiveState::default()), None);
}

#[test]
fn a_new_address_is_offered_after_an_answered_one() {
    const OTHER: &str = "https://login.tailscale.com/a/second";
    let mut check = PendingCheck::default();
    let refused = state(None, Some(refusal_sentence()));
    check.observe(&refused, None);
    check.retire(&refused);
    // The next attempt asked for a check of its own, and this is a new question.
    let again = state(Some(named(OTHER)), None);
    check.observe(&again, None);
    assert_eq!(
        check.pending(&again).and_then(TailscaleCheck::url),
        Some(OTHER)
    );
}

#[test]
fn a_connection_forgets_the_answered_address_too() {
    let mut check = PendingCheck::default();
    let refused = state(None, Some(refusal_sentence()));
    check.observe(&refused, None);
    check.retire(&refused);
    check.clear();
    // The connection that came up forgot the answer, and the host asks again
    // with the same address: what is offered is decided by this connection.
    check.observe(&refused, None);
    assert_eq!(
        check.pending(&refused).and_then(TailscaleCheck::url),
        Some(URL),
        "the same address, asked for again by a new connection, is a new question"
    );
}
