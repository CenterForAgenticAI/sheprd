use super::*;

#[gpui::test]
fn context_lists_direct_chats_even_without_native_activity(cx: &mut TestAppContext) {
    let (view, _peer, cx) = family(cx);
    view.update(cx, |view, cx| {
        hold(view, PARENT, idle());
        let chat = view.chats.pane_mut(PARENT).unwrap();
        chat.rail = true;
        chat.rail_state.tabs.front = Front::Context;
        assert!(view.chat_rail_has_content(view.chats.pane(PARENT).unwrap()));
        cx.notify();
    });
    draw(cx);
    assert!(cx.debug_bounds("chat-rail-section-0").is_some());
    assert!(cx.debug_bounds("chat-board-card-asks").is_some());
    assert!(cx.debug_bounds("chat-board-card-quiet").is_some());
    assert!(cx.debug_bounds("chat-board-card-stranger").is_none());
    assert!(cx.debug_bounds("chat-board").is_none());
}

#[gpui::test]
fn a_resting_worker_follows_its_daemon_until_the_chat_reconnects(cx: &mut TestAppContext) {
    use crate::state::ConnectionStatus;
    use sheprd_client::protocol::AgentStatus;
    use std::time::Instant;

    let (view, _peer, cx) = family(cx);
    view.update(cx, |view, cx| {
        let parent = view.chats.pane(PARENT).unwrap().target.clone();
        let worker = view.chats.pane("quiet").unwrap().target.clone();
        let working = Transcript {
            creator: Some(parent.endpoint.chat_target()),
            status: Status::Working,
            ..idle()
        };
        hold(view, "quiet", working.clone());
        let known = [parent.clone(), worker];
        view.chats
            .reconcile_within(vec![parent], &known, Instant::now(), &mut |_, _, _| {
                Err(Error::Closed)
            });
        assert!(view.chats.has_resting("quiet"));
        let standing = |view: &SheprdWindow| {
            let team = view.chat_team(view.chats.pane(PARENT).unwrap(), cx);
            assert_eq!(team.len(), 1);
            team[0].standing
        };
        view.live.status = ConnectionStatus::Connected;
        assert_eq!(standing(view), Standing::Unknown);
        for (reported, expected) in [
            (AgentStatus::Working, Standing::Working),
            (AgentStatus::Blocked, Standing::Asks),
            (AgentStatus::Done, Standing::Done),
        ] {
            let snapshot = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
            snapshot.agents[0].pane_id = "quiet".into();
            snapshot.agents[0].agent_status = reported;
            assert_eq!(standing(view), expected);
        }
        view.live.status = ConnectionStatus::Disconnected;
        assert_eq!(standing(view), Standing::Unknown);
        view.chats
            .reconcile(known.to_vec(), Instant::now(), &mut |_, _, _| {
                Err(Error::Closed)
            });
        hold(view, "quiet", working);
        assert_eq!(standing(view), Standing::Working);
    });
}
