use super::*;

fn sample_panel(id: &str, title: &str) -> RailPanel {
    RailPanel {
        id: id.to_owned(),
        title: title.to_owned(),
        icon: Some("rocket".to_owned()),
        badge: Some(RailBadge {
            text: "3/5".to_owned(),
            tone: RailTone::Warning,
        }),
        pinned: true,
        below_header: Some(RailProgress {
            id: Some("prog".to_owned()),
            label: None,
            value: Some(3),
            max: 5,
            caption: None,
            tone: RailTone::Success,
            segments: Vec::new(),
            indeterminate: false,
        }),
        body: vec![
            RailComponent::Checklist {
                id: Some("qa".to_owned()),
                items: vec![RailCheckItem {
                    id: "c1".to_owned(),
                    label: "Smoke test".to_owned(),
                    detail: Some("Dark + light".to_owned()),
                    checked: false,
                    interactive: true,
                    badge: None,
                }],
            },
            RailComponent::Actions {
                buttons: vec![RailButton {
                    label: "Tag release".to_owned(),
                    tone: RailTone::Accent,
                    action: RailAction::Draft {
                        prompt: "Tag v0.14.2".to_owned(),
                    },
                }],
            },
        ],
    }
}

#[test]
fn rail_panel_upserts_updates_in_place_and_removes() {
    let mut transcript = Transcript::new("Claude");
    let first = sample_panel("qa", "Release QA");
    transcript
        .apply(&Change::RailPanelUpsert {
            panel: Box::new(first.clone()),
        })
        .unwrap();
    assert_eq!(transcript.rail_panels.len(), 1);
    assert_eq!(transcript.rail_panels[0], first);

    let mut updated = first;
    updated.title = "Release QA (done)".to_owned();
    transcript
        .apply(&Change::RailPanelUpsert {
            panel: Box::new(updated.clone()),
        })
        .unwrap();
    assert_eq!(transcript.rail_panels.len(), 1);
    assert_eq!(transcript.rail_panels[0].title, "Release QA (done)");

    transcript
        .apply(&Change::RailPanelRemove {
            id: "qa".to_owned(),
        })
        .unwrap();
    assert!(transcript.rail_panels.is_empty());
}

#[test]
fn rail_panel_rejects_bad_ids_urls_and_over_limit() {
    let mut bad_id = sample_panel("bad id!", "Bad");
    assert!(bad_id.validate().is_err());

    bad_id.id = "ok-id".to_owned();
    bad_id.body.push(RailComponent::Actions {
        buttons: vec![RailButton {
            label: "Open".to_owned(),
            tone: RailTone::Normal,
            action: RailAction::OpenUrl {
                url: "javascript:alert(1)".to_owned(),
            },
        }],
    });
    assert!(matches!(bad_id.validate(), Err(RailError::InvalidUrl)));

    let mut transcript = Transcript::new("Claude");
    for idx in 0..MAX_RAIL_PANELS {
        transcript
            .apply(&Change::RailPanelUpsert {
                panel: Box::new(sample_panel(&format!("p-{idx}"), "Panel")),
            })
            .unwrap();
    }
    let extra = transcript.apply(&Change::RailPanelUpsert {
        panel: Box::new(sample_panel("p-extra", "Overflow")),
    });
    assert!(matches!(extra, Err(Error::RailPanelLimit)));
}

#[test]
fn rail_panel_round_trips_json_and_command() {
    let panel = sample_panel("bench", "Benchmarks");
    let cmd = Command::UpsertRailPanel {
        panel: Box::new(panel.clone()),
    };
    let encoded = serde_json::to_string(&cmd).unwrap();
    let decoded: Command = serde_json::from_str(&encoded).unwrap();
    assert_eq!(decoded, cmd);
}
