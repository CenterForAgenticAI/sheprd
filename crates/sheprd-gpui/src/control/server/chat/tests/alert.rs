use super::*;
use crate::{control::protocol::app::Switch, sidebar::layout_tests, state::ConnectionStatus};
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
