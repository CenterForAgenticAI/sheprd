use super::*;

fn expire(view: &mut SheprdWindow, cx: &mut Context<SheprdWindow>) {
    view.activation_deadline = Some(Instant::now());
    view.poll_endpoints(cx);
}

/// Over a slow SSH link a large window's activation, its answer, and the
/// first full frame after it can take longer than the activation's time. A
/// healthy host that is still loading must stay selected, not be given up for
/// Local (#1037); only once the client would have ended the request does it.
#[gpui::test]
fn a_slow_remote_activation_keeps_the_host_selected(cx: &mut gpui::TestAppContext) {
    let (fixture, cx) = cx.add_window_view(|window, cx| {
        Fixture(cx.new(|cx| crate::sidebar::layout_tests::fixture_window(window, cx)))
    });
    let view = fixture.update(cx, |fixture, _| fixture.0.clone());
    let (mut endpoint, mut server) = connected_endpoint("ssh:slow");
    // Online in the background, as a saved host is before it is selected.
    endpoint.initial_surface = false;
    let generation = endpoint.generation;
    view.update(cx, |view, cx| {
        view.endpoints.truncate(1);
        view.endpoints.push(endpoint);
        view.selected_endpoint = 1;
        view.options = ConnectOptions::default();
        view.reset_selected(cx);
        project_until(view, cx, "queued activation", |view| {
            view.live.activation.is_some()
        });
    });
    assert!(matches!(
        server.receive(),
        ClientMessage::ClientShellResize { .. }
    ));
    let ClientMessage::ClientShellEndpointRequest { request, .. } = server.receive() else {
        panic!("missing surface activation");
    };
    let activation: serde_json::Value = serde_json::from_str(&request).unwrap();
    assert_eq!(activation["method"], Method::ClientShellSurfaceSet.as_str());
    let id = activation["id"].as_str().unwrap().to_owned();

    // Unanswered past the activation's time: still loading, not lost.
    view.update(cx, |view, cx| {
        expire(view, cx);
        assert_eq!(view.selected_endpoint, 1, "fell back while unanswered");
        assert!(view.local_error.is_none());
        assert_eq!(view.endpoints[1].generation, generation, "reconnected");
        assert!(view.activation_deadline.unwrap() > Instant::now());
        assert!(!view.navigation_ready());
    });

    // Answered, but the first frame has not arrived yet: still loading.
    let response = serde_json::json!({"id": id, "result": {
        "type": "client_shell_surface_set", "active": true,
        "projection_revision": snapshot().revision
    }});
    write_message(
        &mut server.stream,
        &ServerMessage::ClientShellEndpointResponseChunk {
            boot_id: snapshot().boot_id,
            request_id: id.clone(),
            final_chunk: true,
            data: serde_json::to_vec(&response).unwrap(),
        },
        MAX_GRAPHICS_FRAME_SIZE,
    )
    .unwrap();
    view.update(cx, |view, cx| {
        project_until(view, cx, "answered activation", |view| {
            view.live
                .activation
                .as_ref()
                .is_some_and(|activation| activation.revision.is_some())
        });
        assert!(!view.navigation_ready(), "the frame under test is missing");
        expire(view, cx);
        assert_eq!(view.selected_endpoint, 1, "fell back awaiting the frame");
        assert!(view.local_error.is_none());

        // Once the client would have ended the request, it is given up.
        let started = Instant::now()
            .checked_sub(sheprd_client::COMMAND_TIMEOUT)
            .unwrap();
        for (request, since) in &mut view.endpoints[1].answer_clocks {
            if *request == id {
                *since = started;
            }
        }
        expire(view, cx);
        assert_eq!(view.selected_endpoint, 0, "a stalled activation");
        assert!(view.local_error.is_some());
    });
}
