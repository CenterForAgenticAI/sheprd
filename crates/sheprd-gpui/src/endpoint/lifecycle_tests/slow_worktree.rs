use super::*;

/// Herdr 1 answers `worktree.remove` only once `git worktree remove`
/// finishes, and the surface activation fencing the dialog waits behind it.
/// A removal slower than the activation timeout must not be taken for a dead
/// endpoint: giving it up closed the dialog and reattached every chat.
#[gpui::test]
fn activation_behind_a_slow_worktree_remove_keeps_the_endpoint(cx: &mut gpui::TestAppContext) {
    let (fixture, cx) = cx.add_window_view(|window, cx| {
        Fixture(cx.new(|cx| crate::sidebar::layout_tests::fixture_window(window, cx)))
    });
    let view = fixture.update(cx, |fixture, _| fixture.0.clone());
    let (endpoint, mut server) = connected_endpoint("ssh:fixture");
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.endpoints.truncate(1);
            view.endpoints.push(endpoint);
            view.selected_endpoint = 1;
            view.options = ConnectOptions::default();
            view.reset_selected(cx);
            view.activation_deadline = None;
            assert!(view.input_ready());
            crate::menu::workspace_tests::submit_focus_change(
                view,
                Method::WorktreeRemove,
                window,
                cx,
            );
            // The fixture closes the dialog; its answer still lands.
            assert!(!view.input_ready());
        })
    });
    let ClientMessage::ClientShellEndpointRequest { request, .. } = server.receive() else {
        panic!("missing worktree.remove");
    };
    let remove: serde_json::Value = serde_json::from_str(&request).unwrap();
    assert_eq!(remove["method"], Method::WorktreeRemove.as_str());
    let generation = view.read_with(cx, |view, _| view.endpoints[1].generation);
    view.update(cx, |view, cx| {
        project_until(view, cx, "awaited removal", |view| {
            polling::awaits_answer(&view.live)
        });
        // Git is still removing when the activation's time runs out.
        view.activation_deadline = Some(Instant::now());
        view.poll_endpoints(cx);
        assert_eq!(view.selected_endpoint, 1, "the endpoint was given up");
        assert!(view.local_error.is_none());
        assert_eq!(view.endpoints[1].generation, generation, "reconnected");
        assert!(view.activation_deadline.unwrap() > Instant::now());
        assert!(!view.input_ready(), "the fence still holds input");
    });
    // Only once Git answers does the queued activation reach the daemon, and
    // from then on an unanswered activation is given up as before.
    server.respond(&remove);
    let ClientMessage::ClientShellEndpointRequest { request, .. } = server.receive() else {
        panic!("missing surface barrier");
    };
    let barrier: serde_json::Value = serde_json::from_str(&request).unwrap();
    assert_eq!(barrier["method"], Method::ClientShellSurfaceSet.as_str());
    view.update(cx, |view, cx| {
        project_until(view, cx, "answered removal", |view| {
            !polling::awaits_answer(&view.live)
        });
        view.activation_deadline = Some(Instant::now());
        view.poll_endpoints(cx);
        assert_eq!(view.selected_endpoint, 0, "an unanswered activation");
        assert!(view.local_error.is_some());
    });
}
