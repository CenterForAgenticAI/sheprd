use super::*;

fn switch(agent: Option<&str>, model: Option<&str>, pane: Option<&str>) -> ChatOp {
    ChatOp::Switch {
        agent: agent.map(str::to_owned),
        model: model.map(str::to_owned),
        pane: pane.map(str::to_owned),
    }
}

#[gpui::test]
fn chat_switch_validates_agent_model_and_target_pane(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        assert_eq!(
            code(&serve(call(switch(None, None, Some("w1:p1"))), cx)),
            Some(ErrorCode::NoWindow)
        );
    });

    let (view, cx) = cx.add_window_view(fixture_window);
    cx.cx.update(|cx| {
        assert_eq!(
            code(&serve(
                call(switch(Some("unknown"), None, Some("w1:p1"))),
                cx
            )),
            Some(ErrorCode::InvalidRequest)
        );
        assert_eq!(
            code(&serve(call(switch(None, Some("   "), Some("w1:p1"))), cx)),
            Some(ErrorCode::InvalidRequest)
        );
        assert_eq!(
            code(&serve(
                call(switch(Some("claude"), None, Some("w1:p1"))),
                cx
            )),
            Some(ErrorCode::NotFound)
        );
    });
    view.update(cx, |view, _| view.live.snapshot = None);
    cx.cx.update(|cx| {
        assert_eq!(
            code(&serve(call(switch(None, None, None)), cx)),
            Some(ErrorCode::InvalidRequest)
        );
    });
}
