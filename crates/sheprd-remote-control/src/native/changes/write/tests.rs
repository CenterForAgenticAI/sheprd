use super::*;

#[test]
fn one_change_runs_per_checkout_and_its_claim_ends_with_it() {
    let running = Running::default();
    let first = running.claim("/code/app").unwrap();
    assert!(running.claim("/code/app").is_none());
    assert!(running.claim("/code/other").is_some());
    drop(first);
    assert!(running.claim("/code/app").is_some());
}
