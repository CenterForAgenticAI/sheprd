use super::*;
use crate::{
    control::protocol::app::Switch, finish_alerts::FinishAlerts, sidebar::layout_tests,
    state::ConnectionStatus,
};
use std::sync::Arc;

fn alert(switch: Switch, pane: &str) -> ChatOp {
    ChatOp::Alert {
        switch,
        pane: Some(pane.into()),
    }
}

#[gpui::test]
fn an_alert_is_asked_for_and_cancelled(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(fixture_window);
    cx.cx.update(|cx| {
        view.update(cx, |view, _| {
            view.live.snapshot = Some(Arc::new(layout_tests::snapshot(1)));
            view.live.status = ConnectionStatus::Connected;
        });
        for (switch, expected) in [
            (Switch::On, true),
            (Switch::On, true),
            (Switch::Toggle, false),
            (Switch::Toggle, true),
            (Switch::Off, false),
        ] {
            assert_eq!(
                serve(call(alert(switch, "p0")), cx),
                Response::Chat {
                    reply: Reply::Alert {
                        pane_id: "p0".into(),
                        alert: expected,
                    }
                },
                "{switch:?}"
            );
        }
        assert_eq!(
            code(&serve(call(alert(Switch::On, "no-such-pane")), cx)),
            Some(ErrorCode::NotFound)
        );
    });
}

#[gpui::test]
fn a_finished_alert_is_dismissed_after_its_agent_exits(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(fixture_window);
    cx.cx.update(|cx| {
        let target = view.update(cx, |view, cx| {
            view.live.snapshot = Some(Arc::new(layout_tests::snapshot(1)));
            view.live.status = ConnectionStatus::Connected;
            let target = view.pane_target("p0").unwrap();
            view.set_finish_alert(target.clone(), true, cx);
            Arc::make_mut(view.live.snapshot.as_mut().unwrap())
                .agents
                .clear();
            target
        });
        assert_eq!(
            code(&serve(call(alert(Switch::On, "p1")), cx)),
            Some(ErrorCode::NotFound)
        );
        let off = serve(call(alert(Switch::Off, "p0")), cx);
        assert_eq!(code(&off), None, "{off:?}");
        assert!(!FinishAlerts::holds(cx, &target));
        // With neither an agent nor an alert there is nothing to turn off.
        assert_eq!(
            code(&serve(call(alert(Switch::Off, "p0")), cx)),
            Some(ErrorCode::NotFound)
        );
    });
}

/// The caller's host is in the background, and the selected one has a pane of
/// the same ID.
#[gpui::test]
fn a_callers_pane_is_looked_up_on_its_own_host(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(fixture_window);
    cx.cx.update(|cx| {
        let (here, there) = view.update(cx, |view, _| {
            let mut away = crate::endpoint::Endpoint::new(
                "ssh:box".into(),
                "box".into(),
                sheprd_client::ConnectTarget::Ssh {
                    target: "me@box".into(),
                    session: "default".into(),
                },
                true,
            );
            away.never_connect();
            let mut listing = layout_tests::snapshot(1);
            for workspace in &mut listing.workspaces {
                workspace.workspace_id = "away".into();
            }
            listing.boot_id = "away".into();
            away.live.snapshot = Some(Arc::new(listing));
            away.live.status = ConnectionStatus::Connected;
            view.endpoints.push(away);
            view.live.snapshot = Some(Arc::new(layout_tests::snapshot(1)));
            view.live.status = ConnectionStatus::Connected;
            let index = view.endpoints.len() - 1;
            (
                view.named_target(view.selected_endpoint, "p0").unwrap(),
                view.named_target(index, "p0").unwrap(),
            )
        });
        assert_ne!(here, there);
        let from_away = |pane: Option<&str>| Call {
            caller: Caller {
                pane_id: Some("p0".into()),
                workspace_id: Some("away".into()),
                ..Caller::default()
            },
            op: ChatOp::Alert {
                switch: Switch::Toggle,
                pane: pane.map(Into::into),
            },
        };
        for (pane, waits) in [(None, true), (Some("p0"), false)] {
            let response = serve(from_away(pane), cx);
            assert_eq!(code(&response), None, "{response:?}");
            assert_eq!(FinishAlerts::waits(cx, &there), waits);
            assert!(!FinishAlerts::waits(cx, &here), "the selected host's");
        }
    });
}
