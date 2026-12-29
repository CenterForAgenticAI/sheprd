use super::super::prs_ready::others;
use sheprd_chat_protocol::{
    RailAction, RailComponent, RailListItem, RailPanel, RailTone, prs_ready::PANEL_ID,
};

fn list(url: &str) -> RailComponent {
    RailComponent::List {
        id: None,
        items: vec![RailListItem {
            title: url.into(),
            subtitle: None,
            dot: RailTone::default(),
            value: None,
            spark: None,
            badge: None,
            action: Some(RailAction::OpenUrl { url: url.into() }),
            mono: false,
        }],
    }
}

#[core::prelude::v1::test]
fn the_card_adds_only_the_other_pull_requests() {
    let panel = RailPanel {
        id: PANEL_ID.into(),
        title: "Get PRs ready".into(),
        icon: None,
        badge: None,
        pinned: true,
        below_header: None,
        body: vec![
            list("https://github.com/O/r/pull/1"),
            list("https://github.com/o/r/pull/2"),
            RailComponent::Text {
                text: "Not one".into(),
                tone: RailTone::default(),
                bold: false,
                mono: false,
            },
        ],
    };
    let shown = others(&panel, "https://github.com/o/r/pull/1");
    assert_eq!(shown.iter().map(|(at, _)| *at).collect::<Vec<_>>(), [1]);
}
