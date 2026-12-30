use super::*;
use crate::{agent_read::Sets, state::ConnectionStatus};

/// An agent with a reply no one read has a dot at its row's end; the same
/// pane on another host is another agent, and has none.
#[gpui::test]
fn unread_agents_have_a_dot(cx: &mut gpui::TestAppContext) {
    let (_, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| {
            let mut view = fixture_window(window, cx);
            let mut listing = snapshot(1);
            listing.agents.truncate(1);
            listing.agents[0].agent_status = AgentStatus::Idle;
            view.live.snapshot = Some(Arc::new(listing.clone()));
            view.live.status = ConnectionStatus::Connected;
            let mut remote = crate::endpoint::Endpoint::new(
                "ssh:test".into(),
                "Remote".into(),
                ConnectTarget::Ssh {
                    target: "unused".into(),
                    session: "default".into(),
                },
                true,
            );
            remote.live.snapshot = Some(Arc::new(listing));
            remote.live.status = ConnectionStatus::Connected;
            view.endpoints.push(remote);
            view.agent_read = Arc::new(Sets::unread(&[(crate::endpoint::LOCAL, &["p0"])]));
            view
        });
        cx.observe(&view, |_, _, cx| cx.notify()).detach();
        SidebarFixture(view)
    });
    cx.simulate_resize(size(px(800.), px(600.)));
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.refresh();
        full_draw(window, cx).clear(cx);
    });
    let row = cx.debug_bounds("agent-local-p0").unwrap();
    let dot = cx.debug_bounds("agent-unread-local-p0").unwrap();
    assert!(row.contains(&dot.center()), "the dot sits on its row");
    assert!(cx.debug_bounds("agent-unread-ssh:test-p0").is_none());
}

/// An unread agent's text, its trailing time or status included, ends
/// before the dot rather than running under it.
#[gpui::test]
fn an_unread_row_keeps_its_text_clear_of_the_dot(cx: &mut gpui::TestAppContext) {
    let (_, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| {
            let mut view = fixture_window(window, cx);
            let mut listing = snapshot(1);
            listing.agents.truncate(1);
            listing.agents[0].agent_status = AgentStatus::Working;
            listing.agents[0].display_agent = Some("an agent with a very long name ".repeat(8));
            view.live.snapshot = Some(Arc::new(listing));
            view.live.status = ConnectionStatus::Connected;
            view.agent_read = Arc::new(Sets::unread(&[(crate::endpoint::LOCAL, &["p0"])]));
            // The row ends in its status word, the text the dot once covered.
            view.config.sidebar_layout.agents =
                toml::from_str("rows = [[\"state_text\"]]").unwrap();
            view.config.usage.inline = false;
            view
        });
        cx.observe(&view, |_, _, cx| cx.notify()).detach();
        SidebarFixture(view)
    });
    cx.simulate_resize(size(px(800.), px(600.)));
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.refresh();
        full_draw(window, cx).clear(cx);
    });
    let dot = cx.debug_bounds("agent-unread-local-p0").unwrap();
    let column = cx.debug_bounds("column-agent-p0").unwrap();
    assert!(
        column.right() <= dot.left(),
        "the text ends before the dot: {column:?} {dot:?}"
    );
    // The row shows its status word.
    let status = cx.debug_bounds("status-agent-p0").unwrap();
    assert!(
        status.right() <= dot.left(),
        "the status ends before the dot: {status:?} {dot:?}"
    );
}

#[gpui::test]
fn attention_pills_scope_requests_and_replies_without_unfolding(cx: &mut gpui::TestAppContext) {
    use crate::sidebar::search::{Kind, Target};
    let (view, cx) = cx.add_window_view(|window, cx| {
        crate::bind_keys(cx);
        let mut view = fixture_window(window, cx);
        let mut listing = snapshot(2);
        listing.agents[0].agent_status = AgentStatus::Idle;
        listing.agents[1].agent_status = AgentStatus::Blocked;
        view.live.snapshot = Some(Arc::new(listing.clone()));
        view.live.status = ConnectionStatus::Connected;
        view.endpoints[0].live = view.live.clone();
        let mut remote = fixture_remote();
        listing.agents.truncate(1);
        remote.live.snapshot = Some(Arc::new(listing));
        remote.live.status = ConnectionStatus::Connected;
        remote.collapsed = true;
        view.endpoints.push(remote);
        view.agent_read = Arc::new(Sets::unread(&[
            (crate::endpoint::LOCAL, &["p0", "p1"]),
            ("ssh:test", &["p0"]),
        ]));
        view
    });
    cx.simulate_resize(size(px(800.), px(700.)));
    cx.run_until_parked();
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
    let click = |cx: &mut gpui::VisualTestContext, selector| {
        let button = cx.debug_bounds(selector).unwrap();
        cx.simulate_click(button.center(), Modifiers::default());
        cx.run_until_parked();
        cx.update(|window, cx| full_draw(window, cx).clear(cx));
    };
    click(cx, "sidebar-attention-ssh:test");
    view.read_with(cx, |view, cx| {
        assert!(view.endpoints[1].collapsed);
        assert_eq!(view.selected_endpoint, 0);
        let hits = view.sidebar_search_hits(cx);
        assert!(
            matches!(hits.as_slice(), [hit] if hit.kind == Kind::Unread &&
            matches!(&hit.target, Target::Session { endpoint, .. } if endpoint == "ssh:test"))
        );
    });
    click(cx, "filter-sidebar-attention-ssh:test");
    click(cx, "filter-sidebar-attention-all");
    view.read_with(cx, |view, cx| {
        let hits = view.sidebar_search_hits(cx);
        assert_eq!(
            hits.iter().map(|hit| hit.kind).collect::<Vec<_>>(),
            [Kind::Request, Kind::Unread, Kind::Unread]
        );
    });
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
    assert!(cx.debug_bounds("spaces-scroll").is_some());

    // The filter also owns its keys when there is no Spaces field.
    for devices in [false, true] {
        view.update(cx, |view, cx| {
            view.config.show_sidebar_search = devices;
            if devices {
                view.config.layout.mode = crate::config::LayoutMode::Devices;
                view.poll_devices_overview(cx);
            }
            cx.notify();
        });
        cx.update(|window, cx| full_draw(window, cx).clear(cx));
        click(cx, "filter-sidebar-attention-all");
        assert!(cx.debug_bounds("sidebar-search-results").is_some());
        cx.simulate_keystrokes("down escape");
        cx.run_until_parked();
        cx.update(|window, cx| full_draw(window, cx).clear(cx));
        assert!(cx.debug_bounds("sidebar-search-results").is_none());
    }
}

fn marks(value: serde_json::Value) -> Sets {
    Sets::answered(
        crate::endpoint::LOCAL,
        serde_json::from_value(value).unwrap(),
    )
}

#[gpui::test]
fn attention_names_panes_as_the_daemon_does(cx: &mut gpui::TestAppContext) {
    use crate::sidebar::{CoreAgent, agents::listed::Listed};
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = fixture_window(window, cx);
        let mut listing = snapshot(2);
        for agent in &mut listing.agents {
            agent.agent_status = AgentStatus::Idle;
        }
        view.live.snapshot = Some(Arc::new(listing));
        view.live.status = ConnectionStatus::Connected;
        view.endpoints[0].live = view.live.clone();
        view
    });
    view.update(cx, |view, cx| {
        let boot = view.live.snapshot.as_ref().unwrap().boot_id.clone();
        let mut count = |boots: serde_json::Value| {
            let mut answer = serde_json::json!({
                "panes": ["herdr:work:p1"], "requests": ["p0"],
            });
            answer
                .as_object_mut()
                .unwrap()
                .extend(boots.as_object().unwrap().clone());
            view.agent_read = Arc::new(marks(answer));
            view.sidebar_attention(cx).counts[0]
        };
        // The primary's request, never the named session's reply.
        assert_eq!(count(serde_json::json!({ "boot": boot })), 1);
        // The named session's reply, never the primary's request.
        let sessions = serde_json::json!({ "boot": "other", "sessions": { &boot: "work" } });
        assert_eq!(count(sessions), 1);
        let snapshot = view.live.snapshot.clone().unwrap();
        let listed = |agent: usize| Listed::Herdr1 {
            agent: &snapshot.agents[agent],
            snapshot: &snapshot,
        };
        assert_eq!(view.read_agent(0, &listed(1)).unwrap().key, "herdr:work:p1");
        assert_eq!(view.read_pane("p1").unwrap().key, "herdr:work:p1");
        // A session its daemon does not follow has no marks at all.
        view.agent_read = Arc::new(marks(
            serde_json::json!({ "panes": ["p1"], "requests": ["p0"], "boot": "other" }),
        ));
        assert_eq!(view.sidebar_attention(cx).counts[0], 0);
        assert!(view.read_agent(0, &listed(0)).is_none());

        let session = core_agents::session("kept", "1");
        let agent = sheprd_session::Agent {
            pane: "sheprd-7".into(),
            ..session.agents[0].clone()
        };
        let native = Listed::Core(CoreAgent {
            agent: &agent,
            core: None,
            session: &session,
            snapshot: None,
            info: None,
            focused: false,
        });
        assert_eq!(view.read_agent(0, &native).unwrap().key, "sheprd:sheprd-7");
    });
}

#[gpui::test]
fn a_plugin_view_never_hides_an_agent_that_waits(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = fixture_window(window, cx);
        let mut listing = snapshot(2);
        listing.agents[0].agent_status = AgentStatus::Idle;
        listing.agents[1].agent_status = AgentStatus::Blocked;
        listing.agent_view_label = Some("mine".into());
        listing.agent_order = vec!["p0".into()];
        view.live.snapshot = Some(Arc::new(listing));
        view.live.status = ConnectionStatus::Connected;
        view.endpoints[0].live = view.live.clone();
        view
    });
    view.read_with(cx, |view, cx| {
        assert_eq!(view.sidebar_attention(cx).counts[0], 1);
    });
}
