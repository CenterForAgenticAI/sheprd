use super::*;
use crate::pull_request::Tone;

#[core::prelude::v1::test]
fn a_listed_item_settles_only_merged_and_closed() {
    use crate::chat::view::rail::pull_requests::state_tone;
    assert_eq!(state_tone("MERGED"), Some(Tone::Merged));
    assert_eq!(state_tone("closed"), Some(Tone::Attention));
    assert_eq!(state_tone("open"), None);
    assert_eq!(state_tone(""), None);
}

#[core::prelude::v1::test]
fn the_pull_requests_section_folds_on_its_own_like_the_changed_files() {
    use crate::chat::rail_folds::RailFolds;
    let folds = RailFolds::default();
    assert_eq!(
        folds.is_open(RailSection::PullRequests, true),
        folds.is_open(RailSection::Changed, true)
    );
    assert!(folds.is_open(RailSection::PullRequests, false));
}

#[core::prelude::v1::test]
#[allow(clippy::expect_used)]
fn truncated_review_threads_keep_warning_and_signal_incomplete_count() {
    use crate::chat::view::rail::pull_requests::github_stats;
    use sheprd_chat_protocol::RailTone;

    let mut pr = crate::pull_request::fixture().expect("pr fixture");
    pr.comments_count = 0;
    pr.review_threads_total = 1;
    pr.review_comments_count = 5;
    pr.review_threads_unresolved = 0;
    pr.review_threads_truncated = false;
    let stats = github_stats(&pr);
    let comment_stat = stats
        .iter()
        .find(|s| s.icon.as_deref() == Some("💬"))
        .expect("comment stat");
    assert_eq!(comment_stat.label, "5 comments");
    assert_eq!(comment_stat.tone, RailTone::Muted);

    pr.comments_count = 5;
    pr.review_threads_total = 120;
    pr.review_comments_count = 140;
    pr.review_threads_unresolved = 0;
    pr.review_threads_truncated = true;
    let stats = github_stats(&pr);
    let comment_stat = stats
        .iter()
        .find(|s| s.icon.as_deref() == Some("💬"))
        .expect("comment stat");
    assert_eq!(comment_stat.label, "145+ (100+ threads)");
    assert_eq!(comment_stat.tone, RailTone::Warning);

    pr.review_threads_unresolved = 4;
    let stats = github_stats(&pr);
    let comment_stat = stats
        .iter()
        .find(|s| s.icon.as_deref() == Some("💬"))
        .expect("comment stat");
    assert_eq!(comment_stat.label, "145+ (4+ open)");
    assert_eq!(comment_stat.tone, RailTone::Warning);
}
