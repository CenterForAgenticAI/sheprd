use super::*;
use crate::pull_request::{MergeMethod, ci_fixture, fixture, green_fixture};

#[test]
fn only_an_open_clean_pull_request_with_passing_checks_is_ready() {
    let mut failing = ci_fixture().unwrap();
    failing.merge_state_status = MergeState::Clean;
    assert!(!ready(&failing), "a failed check holds it back");
    let mut pr = green_fixture().unwrap();
    assert!(ready(&pr));
    pr.is_draft = true;
    assert!(!ready(&pr));
    pr.is_draft = false;
    pr.merge_state_status = MergeState::Dirty;
    assert!(!ready(&pr));
    pr.merge_state_status = MergeState::Clean;
    pr.state = State::Merged;
    assert!(!ready(&pr));
}

#[test]
fn a_merge_uses_the_queue_or_the_first_allowed_method() {
    let mut pr = fixture().unwrap();
    pr.merge_methods = vec![MergeMethod::Squash, MergeMethod::Merge];
    assert_eq!(merge_action(&pr), Some(Action::Merge(MergeMethod::Squash)));
    pr.merge_queue = true;
    assert_eq!(merge_action(&pr), Some(Action::Land(Landing::Queue)));
    pr.merge_queue = false;
    pr.merge_methods.clear();
    assert_eq!(merge_action(&pr), None);
}

#[test]
fn a_first_click_arms_the_button_for_a_few_seconds() {
    let pr = green_fixture().unwrap();
    let mut merge = RailMerge::default();
    let now = Instant::now();
    let url = pr.url.clone();
    assert_eq!(merge.button("a", &url, Some(&pr), now), MergeButton::Ready);
    assert_eq!(merge.button("a", &url, None, now), MergeButton::Blocked);
    merge.arm("a", now);
    assert_eq!(
        merge.button("a", &url, Some(&pr), now),
        MergeButton::Confirm
    );
    assert_eq!(
        merge.button("b", &url, Some(&pr), now),
        MergeButton::Ready,
        "only the clicked button"
    );
    assert_eq!(
        merge.button("a", &url, Some(&pr), now + CONFIRM_FOR),
        MergeButton::Ready,
        "it lapses"
    );
    assert!(!merge.take_confirmed("a", now + CONFIRM_FOR));
    merge.arm("a", now);
    assert!(merge.take_confirmed("a", now));
    assert!(
        !merge.take_confirmed("a", now),
        "a confirmation is used once"
    );
}
