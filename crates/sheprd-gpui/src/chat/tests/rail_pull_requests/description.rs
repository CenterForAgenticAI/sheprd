//! A pull request's description, read in the app: its first lines in the
//! rail, its own tab, and the sheet, which opens from memory alone.
use super::*;
use crate::{
    SheprdWindow,
    chat::{pr_descriptions::Descriptions, rail_tabs::Front},
};
use gpui::Entity;

const OWN: &str = "https://github.com/sheprd-labs/herdr-gpui/pull/1400";
const BODY: &str = "## Summary\n\nWhat this **changes** for people.\n\n| Before | After |\n| --- | --- |\n| ![a](https://github.com/sheprd-labs/herdr-gpui/raw/x/a.png) | ![b](https://elsewhere.example/b.png) |\n\n## Tests\n\n- one\n- two\n";

fn attached(
    cx: &mut TestAppContext,
) -> (
    Entity<SheprdWindow>,
    Program,
    Peer,
    &mut gpui::VisualTestContext,
) {
    let (view, peer, cx) = open(cx, ConnectTarget::Local);
    // The fixture's daemon lives as long as the test.
    std::mem::forget(peer);
    view.update(cx, |view, _| {
        let snapshot = Arc::make_mut(view.live.snapshot.as_mut().unwrap());
        let tree = snapshot.workspaces[0].worktree.as_mut().unwrap();
        tree.key = crate::sidebar::layout_tests::REPO_KEY.into();
    });
    let program = Program::new();
    let ServerMessage::Snapshot {
        cursor,
        mut transcript,
    } = idle(vec![agent(1, "Opened it.")])
    else {
        unreachable!("idle is a snapshot");
    };
    transcript.pull_requests = [URL, OWN]
        .map(|url| PullRequest::parse(url).unwrap())
        .into();
    let stream = attach_with(
        &view,
        &program,
        ServerMessage::Snapshot { cursor, transcript },
        cx,
    );
    view.update(cx, |view, cx| {
        let mut pr = crate::pull_request::fixture().unwrap();
        pr.url = OWN.into();
        pr.number = 1400;
        view.seed_chat_own_pull_request("w1:p1", pr);
        cx.notify();
    });
    poll(&view, &program, cx);
    (view, program, stream, cx)
}

fn click(name: &'static str, cx: &mut gpui::VisualTestContext) {
    let at = cx.debug_bounds(name).unwrap_or_else(|| panic!("{name}"));
    cx.simulate_click(at.center(), Modifiers::default());
}

#[gpui::test]
fn the_sheet_draws_whole_in_the_frame_that_opens_it(cx: &mut TestAppContext) {
    let (view, program, _stream, cx) = attached(cx);
    // Nothing prepared it: the slowest way to open one.
    cx.update(|window, cx| {
        Descriptions::seed(OWN, BODY, cx);
        view.update(cx, |view, cx| {
            view.open_pr_description("w1:p1", OWN, window, cx);
        });
        // Drawn before any background work could run or answer.
        crate::sidebar::layout_tests::full_draw(window, cx).clear(cx);
    });
    for part in [
        "chat-pr-sheet",
        "chat-pr-sheet-title",
        "chat-pr-facts",
        "chat-pr-description",
        "chat-pr-picture",
        "chat-pr-picture-link",
    ] {
        assert!(cx.debug_bounds(part).is_some(), "{part}");
    }
    assert!(cx.debug_bounds("chat-pr-waiting").is_none());
    // The rail stays in view and in reach beside it.
    let sheet = cx.debug_bounds("chat-viewer").unwrap();
    let rail = cx.debug_bounds("chat-rail").unwrap();
    assert!(sheet.right() <= rail.left() + gpui::px(1.));

    // A press inside keeps it; Escape closes it and nothing went out.
    click("chat-pr-sheet-title", cx);
    poll(&view, &program, cx);
    assert!(view.read_with(cx, |view, _| view.chat_viewer_open("w1:p1")));
    cx.simulate_keystrokes("escape");
    assert!(!view.read_with(cx, |view, _| view.chat_viewer_open("w1:p1")));
    assert_eq!(cx.opened_url(), None);
}

#[gpui::test]
fn the_rail_leads_to_the_sheet_and_the_number_to_github(cx: &mut TestAppContext) {
    let (view, program, _stream, cx) = attached(cx);
    let open =
        |cx: &gpui::VisualTestContext| view.read_with(cx, |view, _| view.chat_viewer_open("w1:p1"));
    // Not read yet, the branch's own opens all the same and says so.
    assert!(cx.debug_bounds("chat-rail-description").is_none());
    click("chat-rail-pull-request-0", cx);
    poll(&view, &program, cx);
    assert!(open(cx));
    assert!(cx.debug_bounds("chat-pr-waiting").is_some());
    // The text shows as soon as it is here.
    cx.update(|_, cx| Descriptions::seed(OWN, BODY, cx));
    cx.update(|window, cx| {
        view.update(cx, |view, cx| view.poll_chat_rail(window, cx));
    });
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-pr-description").is_some());
    click("chat-pr-sheet-close", cx);
    assert!(!open(cx));
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    poll(&view, &program, cx);

    click("chat-rail-description", cx);
    assert!(open(cx));
    assert_eq!(cx.opened_url(), None);
    cx.simulate_keystrokes("escape");
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    poll(&view, &program, cx);
    click("chat-rail-pull-request-page-0", cx);
    assert_eq!(cx.opened_url().as_deref(), Some(OWN));
    assert!(!open(cx));

    // One only mentioned opens here once it was read, else its page.
    // The branch's own takes the rail's height in a small window.
    let rail = cx.debug_bounds("chat-rail").unwrap();
    cx.simulate_event(gpui::ScrollEvent {
        position: rail.center(),
        delta: gpui::ScrollDelta::Pixels(gpui::point(gpui::px(0.), gpui::px(-1_000.))),
        ..Default::default()
    });
    poll(&view, &program, cx);
    click("chat-rail-pull-request-1", cx);
    assert_eq!(cx.opened_url().as_deref(), Some(URL));
    assert!(!open(cx));
    cx.update(|_, cx| Descriptions::seed(URL, "Another.", cx));
    click("chat-rail-pull-request-1", cx);
    assert!(open(cx));
}

#[gpui::test]
fn the_pull_request_has_its_own_tab_which_expands(cx: &mut TestAppContext) {
    let (view, program, _stream, cx) = attached(cx);
    cx.update(|_, cx| Descriptions::seed(OWN, BODY, cx));
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-rail-pr-expand").is_none());
    // The row holds it whole beside the Context's gear, + included.
    let at = |name: &'static str, cx: &mut gpui::VisualTestContext| {
        cx.debug_bounds(name).unwrap_or_else(|| panic!("{name}"))
    };
    let (tab, add) = (
        at("chat-rail-tab-pull-request", cx),
        at("chat-rail-tab-add", cx),
    );
    assert!(tab.right() <= add.left());
    assert!(add.right() <= at("chat-rail-customize", cx).left());
    // At its narrowest the tabs scroll and + stays in reach.
    let width = |width: Option<f32>, cx: &mut gpui::VisualTestContext| {
        view.update(cx, |view, cx| {
            view.chat_rail_width.restore(width);
            cx.notify();
        });
        poll(&view, &program, cx);
    };
    width(Some(180.), cx);
    let (rail, add) = (at("chat-rail", cx), at("chat-rail-tab-add", cx));
    assert!(rail.size.width <= gpui::px(181.), "{rail:?}");
    assert!(add.right() <= at("chat-rail-customize", cx).left());
    assert!(at("chat-rail-customize", cx).right() <= rail.right());
    width(None, cx);
    click("chat-rail-tab-pull-request", cx);
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-rail-pull-request-tab").is_some());
    assert!(cx.debug_bounds("chat-pr-description").is_some());
    assert!(cx.debug_bounds(section()).is_none(), "in place of Context");
    let (expand, page) = (at("chat-rail-pr-expand", cx), at("chat-rail-pr-open", cx));
    assert_eq!(expand.top(), page.top(), "one line");
    click("chat-rail-pr-expand", cx);
    assert!(view.read_with(cx, |view, _| view.chat_viewer_open("w1:p1")));
    cx.simulate_keystrokes("escape");

    // Without a pull request the Context stands in.
    view.update(cx, |view, cx| {
        view.menu.pr_cache = Default::default();
        cx.notify();
    });
    poll(&view, &program, cx);
    view.read_with(cx, |view, _| {
        let chat = view.chats.pane("w1:p1").unwrap();
        assert_eq!(chat.rail_state.tabs.front, Front::PullRequest);
    });
    assert!(cx.debug_bounds("chat-rail-pull-request-tab").is_none());
    assert!(cx.debug_bounds(section()).is_some());
    assert!(cx.debug_bounds("chat-rail-customize").is_some());
}

#[gpui::test]
fn a_long_base_branch_leaves_room_for_the_head(cx: &mut TestAppContext) {
    let (view, program, _stream, cx) = attached(cx);
    cx.update(|_, cx| Descriptions::seed(OWN, BODY, cx));
    view.update(cx, |view, cx| {
        let mut pr = crate::pull_request::fixture().unwrap();
        pr.url = OWN.into();
        pr.number = 1400;
        pr.base_ref_name = "release/a-base-branch-with-a-very-long-name-to-cut-short".into();
        pr.head_ref_name = "feature/a-head-branch-with-a-long-name".into();
        view.seed_chat_own_pull_request("w1:p1", pr);
        cx.notify();
    });
    poll(&view, &program, cx);
    click("chat-rail-tab-pull-request", cx);
    poll(&view, &program, cx);
    let rail = cx.debug_bounds("chat-rail").unwrap();
    let head = cx.debug_bounds("chat-pr-head-branch").unwrap();
    assert!(head.size.width > gpui::px(20.), "{head:?}");
    assert!(head.right() <= rail.right(), "{head:?} in {rail:?}");
}

#[gpui::test]
fn a_description_link_to_a_file_or_screen_does_nothing(cx: &mut TestAppContext) {
    let (view, program, _stream, cx) = attached(cx);
    for (body, opened) in [
        ("[aaaaaaaaaaaa](/etc/hosts)", None),
        ("[aaaaaaaaaaaa](sheprd://workspace/w1)", None),
        (
            "[aaaaaaaaaaaa](https://example.org/x)",
            Some("https://example.org/x"),
        ),
    ] {
        cx.update(|window, cx| {
            Descriptions::seed(OWN, body, cx);
            view.update(cx, |view, cx| {
                view.open_pr_description("w1:p1", OWN, window, cx);
            });
        });
        poll(&view, &program, cx);
        let text = cx.debug_bounds("chat-prose").unwrap();
        cx.simulate_click(
            text.origin + gpui::point(gpui::px(12.), text.size.height * 0.5),
            Modifiers::default(),
        );
        assert_eq!(cx.opened_url().as_deref(), opened, "{body}");
        view.read_with(cx, |view, _| {
            assert!(view.chats.opening_file.is_none(), "{body}");
            assert!(view.chat_viewer_open("w1:p1"), "{body}");
        });
    }
}
