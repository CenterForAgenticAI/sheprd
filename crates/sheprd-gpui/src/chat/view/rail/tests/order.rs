use super::super::order::{is_hidden, reorder, sort_position, toggle_hidden};

#[core::prelude::v1::test]
fn reorder_moves_dragged_section_before_target_or_to_end() {
    let mut order = Vec::new();
    let present: Vec<String> = ["pull_requests", "agent:qa", "plan", "shells", "changed"]
        .into_iter()
        .map(str::to_owned)
        .collect();

    assert!(reorder(
        &mut order,
        &present,
        "shells",
        Some("pull_requests")
    ));
    assert_eq!(
        order,
        ["shells", "pull_requests", "agent:qa", "plan", "changed"]
    );

    assert!(reorder(&mut order, &present, "pull_requests", None));
    assert_eq!(
        order,
        ["shells", "agent:qa", "plan", "changed", "pull_requests"]
    );

    assert!(!reorder(&mut order, &present, "shells", Some("shells")));
}

#[core::prelude::v1::test]
fn hidden_group_hides_matching_agent_panels_and_toggles() {
    let mut hidden = Vec::new();
    assert!(!is_hidden(&hidden, "agent:qa"));
    assert!(!is_hidden(&hidden, "worktree:sec"));
    toggle_hidden(&mut hidden, "agent");
    assert!(is_hidden(&hidden, "agent:qa"));
    assert!(!is_hidden(&hidden, "worktree:sec"));
    assert!(!is_hidden(&hidden, "shells"));
    toggle_hidden(&mut hidden, "agent");
    assert!(!is_hidden(&hidden, "agent:qa"));

    toggle_hidden(&mut hidden, "worktree");
    assert!(is_hidden(&hidden, "worktree:sec"));
    assert!(!is_hidden(&hidden, "agent:qa"));
    toggle_hidden(&mut hidden, "worktree");
    assert!(!is_hidden(&hidden, "worktree:sec"));
}

#[core::prelude::v1::test]
fn sort_position_places_ordered_keys_before_unordered_defaults() {
    let order = vec!["shells".to_owned(), "plan".to_owned()];
    assert!(sort_position(&order, "shells", 0) < sort_position(&order, "plan", 1));
    assert!(sort_position(&order, "plan", 1) < sort_position(&order, "pull_requests", 2));
}

#[core::prelude::v1::test]
fn dragging_with_newly_seen_section_keeps_unrelated_sections_in_place() {
    let mut order = vec!["shells".to_owned(), "pull_requests".to_owned()];
    let present = vec![
        "shells".to_owned(),
        "pull_requests".to_owned(),
        "plan".to_owned(),
    ];
    assert!(reorder(&mut order, &present, "pull_requests", None));
    assert_eq!(order, ["shells", "plan", "pull_requests"]);
}
