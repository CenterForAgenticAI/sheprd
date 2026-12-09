use super::*;
use sheprd_chat_protocol::{RailAction, RailButton, RailComponent, RailPanel, RailTone, RailWhen};

const URL: &str = "https://github.com/o/r/pull/7";

fn button(label: &str, action: RailAction, when: Vec<RailWhen>) -> RailButton {
    RailButton {
        label: label.to_owned(),
        tone: RailTone::Normal,
        action,
        when,
    }
}

fn panel() -> RailPanel {
    let open = RailAction::OpenUrl {
        url: URL.to_owned(),
    };
    let merge = RailAction::MergePullRequest {
        url: URL.to_owned(),
    };
    RailPanel {
        id: "ship".to_owned(),
        title: "Ship".to_owned(),
        icon: None,
        badge: None,
        pinned: false,
        below_header: None,
        body: vec![
            RailComponent::Actions {
                buttons: vec![
                    button("Open", open.clone(), Vec::new()),
                    button("Merge", merge.clone(), Vec::new()),
                    button(
                        "Fix",
                        RailAction::Send {
                            prompt: "fix".to_owned(),
                        },
                        vec![RailWhen::PrConflicts {
                            url: URL.to_owned(),
                        }],
                    ),
                ],
            },
            RailComponent::Actions {
                buttons: vec![button("Merge", merge, Vec::new())],
            },
        ],
    }
}

#[test]
fn a_revision_ten_client_gets_panels_without_live_buttons() {
    let epoch = Cursor::new_epoch();
    let mut transcript = Transcript::new("Claude");
    transcript.rail_panels = vec![panel()];
    let snapshot = ServerMessage::Snapshot {
        cursor: epoch,
        transcript: Box::new(transcript),
    };
    let mut revision_ten = Downgrade::new(10, false, false);
    let Some(ServerMessage::Snapshot { transcript, .. }) = revision_ten.message(snapshot.clone())
    else {
        panic!("a snapshot");
    };
    let shown = &transcript.rail_panels[0];
    assert!(!shown.has_live_buttons());
    assert_eq!(shown.body.len(), 1, "an emptied action row goes");
    assert!(matches!(&shown.body[0], RailComponent::Actions { buttons } if buttons.len() == 1));

    let upsert = Change::RailPanelUpsert {
        panel: Box::new(panel()),
    };
    let Some(ServerMessage::Change {
        change: Change::RailPanelUpsert { panel: sent },
        ..
    }) = revision_ten.message(change(upsert.clone(), 1, epoch))
    else {
        panic!("the upsert");
    };
    assert!(!sent.has_live_buttons());

    let mut current = Downgrade::new(REVISION, false, false);
    assert_eq!(current.message(snapshot.clone()), Some(snapshot));
    let unchanged = change(upsert, 1, epoch);
    assert_eq!(current.message(unchanged.clone()), Some(unchanged));
}
