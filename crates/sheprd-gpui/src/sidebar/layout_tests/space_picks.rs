use super::*;
use crate::{
    automations::{
        Machine, Read, Wanted,
        chat_fixtures::{script, trigger},
    },
    teleport::Host,
};
use gpui::{MouseButton, VisualTestContext};
use sheprd_automation::report::{ForEach, ScriptState};

const FIRST: &str = "row-herdr";
const SECOND: &str = "row-herdr-gpui-sidebar-rendering-regression-investigation";

fn window(cx: &mut gpui::TestAppContext) -> (Entity<SheprdWindow>, &mut VisualTestContext) {
    let (view, cx) = cx.add_window_view(|window, cx| {
        crate::bind_keys(cx);
        let mut view = fixture_window(window, cx);
        view.live.status = crate::state::ConnectionStatus::Connected;
        // The fixture's socket has no host scripts; this computer does.
        view.endpoints[0].connection.target = ConnectTarget::Local;
        let mut status = crate::automations::chat_fixtures::status();
        status.scripts = vec![script(
            "/Users/me/.config/herdr-automate/automations/review.luau",
            None,
            ScriptState::Active,
            vec![trigger(0, Some("review"), Some(ForEach::Space))],
        )];
        let Ok(host) = Host::new(&ConnectTarget::Local) else {
            panic!("this machine's host");
        };
        view.automations.install_for_test(
            Wanted {
                machine: Machine::Local,
                label: "This computer".into(),
                endpoint: None,
                host,
            },
            Read::Ready(Arc::new(status)),
        );
        view
    });
    cx.simulate_resize(size(px(800.), px(672.)));
    cx.run_until_parked();
    draw(cx);
    (view, cx)
}

fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| full_draw(window, cx).clear(cx));
}

fn click(cx: &mut VisualTestContext, row: &'static str, modifiers: Modifiers) {
    let at = point(px(200.), cx.debug_bounds(row).unwrap().center().y);
    cx.simulate_click(at, modifiers);
    draw(cx);
}

fn picked(view: &Entity<SheprdWindow>, cx: &mut VisualTestContext) -> Vec<String> {
    cx.update(|_, cx| {
        let view = view.read(cx);
        view.space_selection.listed(&view.listed_spaces(0, cx))
    })
}

fn focused(view: &Entity<SheprdWindow>, cx: &mut VisualTestContext) -> Option<String> {
    view.read_with(cx, |view, _| {
        view.live
            .snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.workspaces.iter().find(|space| space.focused))
            .map(|space| space.workspace_id.clone())
    })
}

#[gpui::test]
fn cmd_and_shift_pick_spaces_and_a_right_click_offers_their_automations(
    cx: &mut gpui::TestAppContext,
) {
    let (view, cx) = window(cx);
    let endpoint = view.read_with(cx, |view, _| view.endpoints[0].id.clone());
    assert_eq!(focused(&view, cx).as_deref(), Some("w0"));

    // Cmd-click adds the space to the focused one, leaving focus alone.
    click(cx, SECOND, crate::keymap::secondary_key());
    assert_eq!(picked(&view, cx), ["w0", "w1"]);
    assert_eq!(focused(&view, cx).as_deref(), Some("w0"));
    for id in ["w0", "w1"] {
        assert!(
            cx.debug_bounds(format!("space-picked-{endpoint}-{id}").leak())
                .is_some(),
            "{id} shows as picked"
        );
    }

    // A right-click on a picked space lists the per-space automations.
    let row = cx.debug_bounds(SECOND).unwrap().center();
    cx.simulate_mouse_down(row, MouseButton::Right, Modifiers::default());
    cx.simulate_mouse_up(row, MouseButton::Right, Modifiers::default());
    draw(cx);
    view.read_with(cx, |view, _| {
        assert_eq!(view.menu.page, Some(crate::menu::Page::SpaceAutomations));
    });
    assert!(cx.debug_bounds("space-automations-header").is_some());
    assert!(cx.debug_bounds("space-automation-0").is_some());
    let offer = cx.update(|_, cx| view.read(cx).space_offer(cx).unwrap());
    assert_eq!(offer.spaces, ["w0", "w1"]);
    assert_eq!(offer.skipped, 0);
    assert_eq!(offer.automations[0].trigger, "review");

    // Clear Selection ends the pick and the menu.
    let clear = cx.debug_bounds("space-selection-clear").unwrap().center();
    cx.simulate_click(clear, Modifiers::none());
    draw(cx);
    assert!(picked(&view, cx).is_empty());
    view.read_with(cx, |view, _| assert!(view.menu.page.is_none()));

    // Shift takes the range from the focused space; Cmd then drops one.
    click(cx, SECOND, Modifiers::shift());
    assert_eq!(picked(&view, cx), ["w0", "w1"]);
    click(cx, FIRST, crate::keymap::secondary_key());
    assert_eq!(picked(&view, cx), ["w1"]);

    // A right-click on a space that is not picked opens its own menu.
    let first = cx.debug_bounds(FIRST).unwrap().center();
    cx.simulate_mouse_down(first, MouseButton::Right, Modifiers::default());
    cx.simulate_mouse_up(first, MouseButton::Right, Modifiers::default());
    draw(cx);
    view.read_with(cx, |view, _| {
        assert_eq!(view.menu.page, Some(crate::menu::Page::Workspace));
    });
    cx.update(|window, cx| view.update(cx, |view, cx| view.dismiss_menu(window, cx)));
    draw(cx);

    // A plain click focuses as before and ends the pick.
    click(cx, SECOND, Modifiers::none());
    assert!(picked(&view, cx).is_empty());
    assert!(
        cx.debug_bounds(format!("space-picked-{endpoint}-w1").leak())
            .is_none()
    );
}
