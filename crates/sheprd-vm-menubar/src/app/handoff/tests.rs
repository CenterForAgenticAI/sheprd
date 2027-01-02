#![allow(clippy::unwrap_used)]
use super::*;

#[test]
fn default_is_detailed_with_local_permission_required() {
    let prefs = sheprd_vm_menubar::prefs::Prefs::default();
    assert_eq!(prefs.note_mode, NoteMode::Detailed);
    assert!(!prefs.allow_ollama);
    assert_eq!(prefs.vision_model, VisionModel::Medium);
}

use crate::app::{shell::Data, theme};
use chrono::Local;
use gpui::{TestAppContext, WindowAppearance};
use sheprd_machine_broker_client::protocol::OwnerKind;
use sheprd_vm_menubar::{clock::Clock, model::BrokerSnapshot};

fn review_fixture(window: &mut Window, cx: &mut Context<AppView>) -> AppView {
    let data = Data {
        snapshot: BrokerSnapshot::default(),
        history: None,
        agent_log: None,
        now_ms: 0,
    };
    let mut view = AppView::with_data(
        data,
        Clock {
            zone: Local,
            twelve_hour: false,
        },
        cx,
    );
    let target = Target {
        machine: "storefront-qa".into(),
        lease: LeaseId::new("sample"),
        recipient: Owner::new("test", "Codex", OwnerKind::Agent).unwrap(),
    };
    view.prepare_handoff(target, window, cx);
    let session = view.handoff.as_mut().unwrap();
    session.allowed = true;
    session.reviewed = true;
    session.summary=Some(Field::new("1. Harbor offered to connect GitHub.\n2. The repository picker showed acme/storefront selected.\n3. Harbor now shows GitHub as connected.".into(),5,window,cx));
    session.status = "Check the draft for mistakes or private information.";
    session.personal = Field::new(
        "I left the other repositories disconnected.".into(),
        2,
        window,
        cx,
    );
    view.show_sheet(Sheet::HandBack, window, cx);
    view
}

#[gpui::test]
fn review_retains_user_edits_and_rejects_expired_leases(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        theme::apply(WindowAppearance::Light, cx);
    });
    let handle = cx.add_window(review_fixture);
    handle
        .update(cx, |view, window, cx| {
            assert!(view.reviewed_action(true, cx).is_none());
            assert!(view.reviewed_action(false, cx).is_none());
            view.close_sheet(window, cx);
            let session = view.handoff.as_mut().unwrap();
            assert!(session.note(cx).screen_summary.contains("GitHub"));
            session.reset(NoteMode::Manual);
            let note = session.note(cx);
            assert!(note.screen_summary.is_empty());
            assert!(note.user_note.contains("disconnected"));
            view.clear_handoff(window, cx);
            assert!(view.handoff.is_none());
        })
        .unwrap();
}
