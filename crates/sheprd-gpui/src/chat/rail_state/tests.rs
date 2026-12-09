use super::*;
use sheprd_chat_protocol::RailCheckItem;

fn check_panel(panel_id: &str, item_ids: &[&str]) -> RailPanel {
    RailPanel {
        id: panel_id.to_owned(),
        title: panel_id.to_owned(),
        icon: None,
        badge: None,
        pinned: false,
        below_header: None,
        body: vec![
            RailComponent::Checklist {
                id: None,
                items: item_ids
                    .iter()
                    .map(|id| RailCheckItem {
                        id: (*id).to_owned(),
                        label: (*id).to_owned(),
                        detail: None,
                        checked: false,
                        interactive: true,
                        badge: None,
                    })
                    .collect(),
            },
            RailComponent::Group {
                id: Some("grp".to_owned()),
                title: "Group".to_owned(),
                badge: None,
                open: false,
                items: vec![RailCheckItem {
                    id: "nested".to_owned(),
                    label: "Nested".to_owned(),
                    detail: None,
                    checked: false,
                    interactive: true,
                    badge: None,
                }],
            },
            RailComponent::Toggle {
                id: "sw".to_owned(),
                label: "Switch".to_owned(),
                value: false,
            },
            RailComponent::Choice {
                id: "mode".to_owned(),
                options: vec!["a".to_owned(), "b".to_owned()],
                value: Some("a".to_owned()),
            },
        ],
    }
}

#[test]
fn retain_panels_prunes_removed_panels_and_removed_controls() {
    let mut state = RailPanelState::default();
    state.toggle_panel("old");
    state.toggle_panel("live");
    state.toggle_group("old", "grp", false);
    state.toggle_group("live", "grp", false);
    state.toggle_check("old", "item", false);
    state.toggle_check("live", "keep", false);
    state.toggle_check("live", "drop", false);
    state.toggle_check("live", "nested", false);
    state.toggle_switch("old", "sw", false);
    state.toggle_switch("live", "sw", false);
    state.set_choice("old", "mode", "b".to_owned());
    state.set_choice("live", "mode", "b".to_owned());

    state.retain_panels(&[check_panel("live", &["keep"])], &[]);

    assert!(state.is_panel_open("old"));
    assert!(!state.is_panel_open("live"));
    assert!(!state.is_group_open("old", "grp", false));
    assert!(state.is_group_open("live", "grp", false));
    assert!(!state.is_checked("old", "item", false));
    assert!(state.is_checked("live", "keep", false));
    assert!(!state.is_checked("live", "drop", false));
    assert!(state.is_checked("live", "nested", false));
    assert!(!state.is_toggled("old", "sw", false));
    assert!(state.is_toggled("live", "sw", false));
    assert_eq!(state.choice("old", "mode", "a"), "a");
    assert_eq!(state.choice("live", "mode", "a"), "b");
}

#[test]
fn controls_still_respond_at_capacity_via_oldest_eviction() {
    let mut state = RailPanelState::default();
    for i in 0..MAX_STATE_ENTRIES {
        state.toggle_check("p", &format!("c{i}"), false);
        state.toggle_switch("p", &format!("s{i}"), false);
        state.set_choice("p", &format!("m{i}"), "b".to_owned());
    }
    assert_eq!(state.checks.len(), MAX_STATE_ENTRIES);
    assert_eq!(state.toggles.len(), MAX_STATE_ENTRIES);
    assert_eq!(state.choices.len(), MAX_STATE_ENTRIES);

    state.toggle_check("p", "fresh", false);
    state.toggle_switch("p", "fresh", false);
    state.set_choice("p", "fresh", "b".to_owned());

    assert!(state.is_checked("p", "fresh", false));
    assert!(state.is_toggled("p", "fresh", false));
    assert_eq!(state.choice("p", "fresh", "a"), "b");
    assert_eq!(state.checks.len(), MAX_STATE_ENTRIES);
    assert!(!state.is_checked("p", "c0", false));
}

#[test]
fn retain_panels_keeps_worktree_state_distinct_from_tab_panels() {
    use sheprd_chat_protocol::{RailSource, WorktreeRailPanel};

    let mut state = RailPanelState::default();
    let wt_key = worktree_state_key("security");
    state.toggle_panel("security");
    state.toggle_panel(&wt_key);
    state.toggle_check(&wt_key, "keep", false);

    let wt = WorktreeRailPanel {
        panel: check_panel("security", &["keep"]),
        source: RailSource::Automation,
        owner: Some("audit".to_owned()),
        run_id: Some(1),
        updated_at: None,
    };
    state.retain_panels(&[], &[wt]);

    // Tab panel "security" was pruned, while worktree panel "security" stayed.
    assert!(state.is_panel_open("security"));
    assert!(!state.is_panel_open(&wt_key));
    assert!(state.is_checked(&wt_key, "keep", false));
}
