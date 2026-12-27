use crate::{
    SheprdWindow,
    overview::State,
    sidebar::{
        ActivityPanel,
        layout_tests::{SidebarFixture, fixture_window, full_draw, snapshot},
    },
    state::ConnectionStatus,
};
use gpui::{AppContext as _, Bounds, Entity, Modifiers, Pixels, VisualTestContext, px, size};
use sheprd_client::protocol::AgentStatus;
use std::sync::Arc;

/// A connected window with the bar, a blocked, a working, and a finished
/// agent, on
/// the Overview.
pub(super) fn fixture(
    cx: &mut gpui::TestAppContext,
) -> (Entity<SheprdWindow>, &mut VisualTestContext) {
    let (view, cx) = window(cx);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.show_activity_panel(ActivityPanel::Overview, window, cx);
            view.poll_overview(cx);
        })
    });
    draw(cx);
    (view, cx)
}

/// The fixture's window before it shows the Overview.
pub(super) fn window(
    cx: &mut gpui::TestAppContext,
) -> (Entity<SheprdWindow>, &mut VisualTestContext) {
    let (fixture, cx) = cx.add_window_view(|window, cx| {
        crate::bind_keys(cx);
        let view = cx.new(|cx| {
            let mut view = fixture_window(window, cx);
            view.config.sidebar_style.activity_bar = true;
            let mut shown = snapshot(2);
            shown.focused_workspace_id = Some("w0".into());
            shown.focused_tab_id = Some("t0".into());
            shown.agents[0].agent_status = AgentStatus::Blocked;
            let mut done = shown.agents[0].clone();
            done.pane_id = "p2".into();
            done.name = Some("finished".into());
            done.display_agent = None;
            done.agent_status = AgentStatus::Done;
            shown.agents.push(done);
            view.live.snapshot = Some(Arc::new(shown));
            view.live.status = ConnectionStatus::Connected;
            view
        });
        cx.observe(&view, |_, _, cx| cx.notify()).detach();
        SidebarFixture(view)
    });
    cx.simulate_resize(size(px(1200.), px(800.)));
    let view = cx.update(|_, cx| fixture.read(cx).0.clone());
    (view, cx)
}

pub(super) fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        window.refresh();
        full_draw(window, cx).clear(cx);
    });
}

/// The bounds an element drew with; selectors built at run time are leaked,
/// as the test context keeps only static ones.
pub(super) fn bounds(
    cx: &mut VisualTestContext,
    selector: impl Into<String>,
) -> Option<Bounds<Pixels>> {
    let selector: &'static str = Box::leak(selector.into().into_boxed_str());
    cx.debug_bounds(selector)
}

pub(super) fn click(cx: &mut VisualTestContext, selector: impl Into<String>) {
    let selector = selector.into();
    let bounds = bounds(cx, selector.clone()).unwrap_or_else(|| panic!("{selector}"));
    cx.simulate_click(bounds.center(), Modifiers::default());
    draw(cx);
}

/// The selector part of the row whose agent is in `state`.
pub(super) fn row(view: &Entity<SheprdWindow>, cx: &mut VisualTestContext, state: State) -> String {
    cx.update(|_, cx| {
        view.read(cx)
            .overview_rows(cx)
            .into_iter()
            .find(|row| row.state == state)
            .map(|row| row.key.selector())
            .unwrap()
    })
}

#[gpui::test]
fn the_overview_leads_with_what_needs_the_user(cx: &mut gpui::TestAppContext) {
    let (view, cx) = fixture(cx);
    let page = cx.debug_bounds("overview").unwrap();
    // It takes the body beside the bar, with the status bar under it.
    assert_eq!(
        page.left(),
        cx.debug_bounds("activity-bar").unwrap().right()
    );
    assert!(cx.debug_bounds("connection-status").unwrap().top() >= page.bottom());
    // A worktree build's banner sits at the window's foot here too.
    if let Some(banner) = cx.debug_bounds("worktree-banner") {
        assert!(banner.top() >= cx.debug_bounds("connection-status").unwrap().bottom());
        assert!(banner.top() > page.top());
    }
    let needs = cx.debug_bounds("overview-needs").unwrap();
    let (blocked, working) = (
        row(&view, cx, State::Blocked),
        row(&view, cx, State::Working),
    );
    let blocked = bounds(cx, format!("overview-row-{blocked}")).unwrap();
    let working = bounds(cx, format!("overview-row-{working}")).unwrap();
    assert!(needs.contains(&blocked.center()));
    assert!(!needs.contains(&working.center()));
    assert!(working.top() > needs.bottom());
    // Finished work, which waits on the user, comes before working agents.
    let done = row(&view, cx, State::Done);
    let ready = bounds(cx, format!("overview-row-{done}")).unwrap();
    assert!(ready.top() > needs.bottom() && ready.bottom() <= working.top());
    // The top Fleet Strip sits above the list instead of taking a side column.
    assert!(cx.debug_bounds("overview-hosts").unwrap().bottom() <= needs.top());
    // The bar counts what needs the user, and its icon pulses while an
    // agent works.
    assert_eq!(cx.update(|_, cx| view.read(cx).overview_needing()), 1);
    assert_eq!(cx.update(|_, cx| view.read(cx).overview_working()), 1);
}

#[gpui::test]
fn settling_a_row_moves_it_to_the_settled_shelf_and_back(cx: &mut gpui::TestAppContext) {
    let (view, cx) = fixture(cx);
    let blocked = row(&view, cx, State::Blocked);
    click(cx, format!("overview-settle-{blocked}"));
    let row_selector = format!("overview-row-{blocked}");
    assert!(bounds(cx, row_selector.clone()).is_none());
    cx.update(|_, cx| view.update(cx, |view, cx| view.poll_overview(cx)));
    assert_eq!(cx.update(|_, cx| view.read(cx).overview_needing()), 0);

    click(cx, "overview-settled");
    assert!(bounds(cx, row_selector.clone()).is_some());
    click(cx, format!("overview-restore-{blocked}"));
    let needs = cx.debug_bounds("overview-needs").unwrap();
    assert!(needs.contains(&bounds(cx, row_selector.clone()).unwrap().center()));
}

#[gpui::test]
fn a_snooze_preset_holds_the_row_until_its_time(cx: &mut gpui::TestAppContext) {
    let (view, cx) = fixture(cx);
    let blocked = row(&view, cx, State::Blocked);
    click(cx, format!("overview-snooze-{blocked}"));
    assert!(cx.debug_bounds("overview-snooze-menu").is_some());
    click(cx, "overview-snooze-preset-0");
    assert!(cx.debug_bounds("overview-snooze-menu").is_none());
    assert!(bounds(cx, format!("overview-row-{blocked}")).is_none());
    let sections = cx.update(|_, cx| view.read(cx).overview_sections(cx));
    assert_eq!(sections.snoozed.len(), 1);
    assert!(sections.needs.is_empty());
}

#[gpui::test]
fn pinning_a_row_leads_the_list_with_it(cx: &mut gpui::TestAppContext) {
    let (view, cx) = fixture(cx);
    let working = row(&view, cx, State::Working);
    click(cx, format!("overview-pin-{working}"));
    let pinned = bounds(cx, format!("overview-row-{working}")).unwrap();
    assert!(pinned.bottom() <= cx.debug_bounds("overview-needs").unwrap().top());
}

#[gpui::test]
fn the_top_fleet_strip_opens_host_details_in_a_popover(cx: &mut gpui::TestAppContext) {
    let (view, cx) = fixture(cx);
    let host = cx.update(|_, cx| view.read(cx).endpoints[0].id.clone());
    let card = format!("overview-host-card-{host}");
    assert!(bounds(cx, card.clone()).is_none());
    click(cx, format!("overview-host-{host}"));
    assert!(bounds(cx, card.clone()).is_some());
    click(cx, "overview-host-popover-close");
    assert!(bounds(cx, card).is_none());
}

#[gpui::test]
fn opening_a_row_shows_its_agent_among_the_terminals(cx: &mut gpui::TestAppContext) {
    let (view, cx) = fixture(cx);
    let blocked = row(&view, cx, State::Blocked);
    // A click shows the row in the inspector; its Open shows the agent.
    click(cx, format!("overview-row-{blocked}"));
    assert_eq!(
        cx.update(|_, cx| view.read(cx).activity.panel),
        ActivityPanel::Overview
    );
    click(cx, "overview-inspector-open");
    assert_eq!(
        cx.update(|_, cx| view.read(cx).activity.panel),
        ActivityPanel::Workspaces
    );
    assert!(cx.debug_bounds("overview").is_none());
}

#[gpui::test]
fn a_narrow_window_keeps_the_fleet_strip_and_titles_readable(cx: &mut gpui::TestAppContext) {
    let (view, cx) = fixture(cx);
    cx.simulate_resize(size(px(760.), px(700.)));
    draw(cx);
    assert!(cx.debug_bounds("overview-hosts").is_some());
    let blocked = row(&view, cx, State::Blocked);
    let title = bounds(cx, format!("overview-title-{blocked}")).unwrap();
    assert!(title.size.width >= px(140.), "{title:?}");
    let row = bounds(cx, format!("overview-row-{blocked}")).unwrap();
    assert!(row.right() <= cx.debug_bounds("overview-list").unwrap().right());
}

#[gpui::test]
fn status_pills_search_and_grouping_narrow_and_regroup_the_list(cx: &mut gpui::TestAppContext) {
    let (view, cx) = fixture(cx);
    let blocked = row(&view, cx, State::Blocked);
    let working = row(&view, cx, State::Working);

    // Status pill filters to Needs you only; clicking again clears.
    click(cx, "overview-filter-needs");
    assert!(bounds(cx, format!("overview-row-{blocked}")).is_some());
    assert!(bounds(cx, format!("overview-row-{working}")).is_none());
    click(cx, "overview-filter-needs");
    assert!(bounds(cx, format!("overview-row-{working}")).is_some());

    // Search filters by text and shows empty-filter message when nothing matches.
    cx.update(|_, cx| {
        let search = view.read(cx).overview.search.clone();
        search.update(cx, |input, cx| input.set_text_at("zzz-no-match", 12, cx));
    });
    draw(cx);
    assert!(cx.debug_bounds("overview-no-matches").is_some());
    click(cx, "overview-search-clear");
    assert!(cx.debug_bounds("overview-no-matches").is_none());
    assert!(bounds(cx, format!("overview-row-{blocked}")).is_some());

    // Group-by switches cleanly between Repo, Host, and Status.
    click(cx, "overview-group-repo");
    assert!(bounds(cx, format!("overview-row-{blocked}")).is_some());
    assert!(bounds(cx, format!("overview-row-{working}")).is_some());
    click(cx, "overview-group-host");
    assert!(bounds(cx, format!("overview-row-{blocked}")).is_some());
    click(cx, "overview-group-status");
    assert!(cx.debug_bounds("overview-needs").is_some());
}

#[gpui::test]
fn nothing_shows_for_groups_with_nothing_in_them(cx: &mut gpui::TestAppContext) {
    let (view, cx) = fixture(cx);
    let blocked = row(&view, cx, State::Blocked);
    click(cx, format!("overview-settle-{blocked}"));
    // Nothing needs the user now: no card says so.
    assert!(cx.debug_bounds("overview-needs").is_none());
    assert!(cx.debug_bounds("overview").is_some());
}

/// The board lists merged work in a column of its own, so its Ready pill
/// neither counts nor shows it.
#[gpui::test]
fn the_boards_ready_pill_shows_what_it_counts(cx: &mut gpui::TestAppContext) {
    use crate::overview::filter::StatusFilter;
    use sheprd_chat_protocol::{Cursor, PullRequest, PullRequestAction, ServerMessage, Transcript};

    let (view, cx) = fixture(cx);
    view.update(cx, |view, cx| {
        super::answers::attach(view, "p2", crate::chat::Surface::Herdr, Vec::new());
        let mut pull = PullRequest::parse("https://github.com/acme/ledger/pull/412").unwrap();
        pull.actions = vec![PullRequestAction::Created, PullRequestAction::Merged];
        let transcript = Transcript {
            pull_requests: vec![pull],
            ..Transcript::default()
        };
        let session = &mut view.chats.pane_mut("p2").unwrap().session;
        session
            .receive(ServerMessage::Snapshot {
                cursor: Cursor::new_epoch(),
                transcript: Box::new(transcript),
            })
            .unwrap();
        view.poll_overview(cx);

        let shown = |view: &mut SheprdWindow, board: bool, cx: &gpui::App| {
            view.overview.board = board;
            view.overview.status_filter = StatusFilter::Ready;
            let counted = view.overview_ready_count(&view.overview_base_sections(cx));
            (counted, view.overview_page_sections(cx).active_count())
        };
        assert_eq!(shown(view, false, cx), (1, 1));
        assert_eq!(shown(view, true, cx), (0, 0));
    });
}
