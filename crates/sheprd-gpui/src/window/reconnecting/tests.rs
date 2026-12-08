//! Which surface carries a Tailscale check: the prompt over the box the tabs
//! fill is the one that shows whether or not a terminal exists, so the card
//! over the terminal stands down while a check is pending. The check also
//! reaches the window as a sentence rather than as a typed failure — the
//! transport reports `PermissionDenied` — and a surface reading only the
//! failure would offer nothing for it, which is what these tests pin.

#![allow(clippy::unwrap_used, clippy::expect_used)]

// Named imports, not `super::*`: the parent pulls `gpui` in with a glob, and a
// glob-imported macro of the same name would take a plain `#[test]` over.
use super::SheprdWindow;
use crate::{LiveState, sidebar::layout_tests, state::ConnectionStatus};
use gpui::{Bounds, Modifiers, Pixels, TestAppContext, VisualTestContext, px, size};
use sheprd_client::{
    SshFailure, TailscaleCheck,
    protocol::{FrameData, PaneSurfaceFrame},
};
use sheprd_i18n::{Locale, Pseudo};
use std::sync::Arc;

const URL: &str = "https://login.tailscale.com/a/o84652-335960037";

/// GPUI double-buffers debug bounds; draw both buffers before asking.
fn draw(cx: &mut VisualTestContext) {
    for _ in 0..2 {
        cx.update(|window, cx| window.draw(cx).clear(cx));
    }
}

/// The sentence a `PermissionDenied` refusal leaves, in the shape the client
/// writes it: the address sits mid-line, with advice after it.
fn refusal_sentence() -> String {
    format!(
        "Tailscale SSH wants you to verify your identity: open {URL} to authenticate, then try again"
    )
}

/// A connection with a frame on screen, and then lost: the window keeps the
/// picture, dimmed, which is what puts the card over the terminal at all.
fn lose_a_presented_frame(view: &mut SheprdWindow) {
    let snapshot = Arc::new(layout_tests::snapshot(1));
    let mut live = LiveState::default();
    live.status = ConnectionStatus::Connected;
    live.surface = Some(Arc::new(PaneSurfaceFrame {
        boot_id: snapshot.boot_id.clone(),
        projection_revision: snapshot.revision,
        surface_revision: snapshot.revision,
        frame: FrameData {
            cells: Vec::new(),
            width: 0,
            height: 0,
            cursor: None,
            hyperlinks: Vec::new(),
            graphics: Vec::new(),
        },
        panes: Vec::new(),
        splits: Vec::new(),
        popup: None,
        graphics: Default::default(),
    }));
    live.snapshot = Some(snapshot);
    view.presentation.frame(&live);
    view.presentation.hold();
}

fn pending(view: &mut SheprdWindow, failure: Option<SshFailure>, error: Option<String>) {
    let endpoint = &mut view.endpoints[0];
    endpoint.live.ssh_failure = failure;
    endpoint.live.error = error;
    endpoint.observe_tailscale();
}

#[gpui::test]
fn a_pending_check_has_the_prompt_and_not_the_card(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(layout_tests::fixture_window);
    view.update(cx, |view, _| {
        lose_a_presented_frame(view);
        assert!(view.reconnecting(), "a lost picture puts the card up");
        pending(
            view,
            Some(SshFailure::Tailscale(
                TailscaleCheck::from_address(URL).unwrap(),
            )),
            None,
        );
    });
    view.update(cx, |view, cx| {
        assert!(view.awaiting_tailscale());
        assert!(
            view.render_reconnecting(cx).is_none(),
            "the card must not be a second, dimmer copy of the prompt"
        );
        assert!(
            view.render_tailscale_prompt(cx).is_some(),
            "the address is the one thing the user can act on"
        );
    });
}

/// The same check, arriving the way the transport actually reports it.
#[gpui::test]
fn a_check_the_transport_reported_as_text_is_still_a_check(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(layout_tests::fixture_window);
    view.update(cx, |view, _| pending(view, None, Some(refusal_sentence())));
    view.update(cx, |view, cx| {
        assert!(view.awaiting_tailscale(), "the sentence names a check");
        assert!(view.render_tailscale_prompt(cx).is_some());
    });
}

/// Nothing waits: the card is free to say why the host dropped, and the prompt
/// stays out of the way.
#[gpui::test]
fn without_a_check_the_card_speaks_for_itself(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(layout_tests::fixture_window);
    view.update(cx, |view, _| lose_a_presented_frame(view));
    view.update(cx, |view, cx| {
        assert!(!view.awaiting_tailscale());
        assert!(view.render_reconnecting(cx).is_some());
        assert!(view.render_tailscale_prompt(cx).is_none());
    });
}

/// The prompt says what to do, and offers both things a person needs: the
/// address to open, and — once it has been answered in a browser, where this app
/// cannot see the answer land — the retry that ends the wait instead of leaving
/// the prompt up for the longest retry delay.
#[gpui::test]
fn the_prompt_offers_the_address_and_the_retry_that_ends_it(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(layout_tests::fixture_window);
    view.update(cx, |view, _| {
        pending(
            view,
            Some(SshFailure::Tailscale(
                TailscaleCheck::from_address(URL).unwrap(),
            )),
            None,
        );
    });
    cx.run_until_parked();
    cx.simulate_resize(size(px(900.), px(700.)));
    draw(cx);
    let card = cx
        .debug_bounds("tailscale-prompt")
        .expect("the prompt draws");
    for selector in ["tailscale-address", "tailscale-open", "tailscale-reconnect"] {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} draws in the prompt"));
        assert!(
            card.contains(&bounds.center()),
            "{selector} sits in the prompt: {bounds:?} is not in {card:?}"
        );
    }
}

/// Drawing the retry is not wiring it: a button with no listener would still
/// sit in the prompt while the check kept the host waiting for the longest
/// delay. Pressing it must retire the answered address and dial now, which is
/// what closes the prompt a person can see.
#[gpui::test]
fn the_prompts_retry_dials_at_once_and_closes_the_prompt(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(layout_tests::fixture_window);
    view.update(cx, |view, _| {
        pending(
            view,
            Some(SshFailure::Tailscale(
                TailscaleCheck::from_address(URL).unwrap(),
            )),
            None,
        );
    });
    cx.run_until_parked();
    cx.simulate_resize(size(px(900.), px(700.)));
    draw(cx);
    let dialled = view.update(cx, |view, _| view.endpoints[0].generation);
    let retry = cx
        .debug_bounds("tailscale-reconnect")
        .expect("the retry draws in the prompt");
    cx.simulate_click(retry.center(), Modifiers::default());
    cx.run_until_parked();
    view.update(cx, |view, cx| {
        assert!(
            view.endpoints[0].tailscale_check().is_none(),
            "the address the user says they answered is retired, not offered again"
        );
        assert!(
            view.endpoints[0].generation > dialled,
            "the host is dialled on the click, not when the longest delay comes due"
        );
        assert!(
            view.render_tailscale_prompt(cx).is_none(),
            "the prompt closes with the click that ends its wait"
        );
    });
}

/// The longest address the client holds: a token at the bound a banner can
/// make Sheprd keep, so the address row is as wide as the prompt allows.
fn longest_address() -> String {
    let token: String = "abcdefghijklmnopqrstuvwxyz0123456789"
        .chars()
        .cycle()
        .take(128)
        .collect();
    format!("https://login.tailscale.com/a/{token}")
}

/// Whether `inner` lies wholly inside `outer`. A centre inside `outer` is not
/// the same claim: a button wider than the prompt still has its middle in it.
fn fits(inner: &Bounds<Pixels>, outer: &Bounds<Pixels>) -> bool {
    inner.left() >= outer.left()
        && inner.right() <= outer.right()
        && inner.top() >= outer.top()
        && inner.bottom() <= outer.bottom()
}

fn drawn(cx: &mut VisualTestContext, selector: &'static str) -> Bounds<Pixels> {
    cx.debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} draws"))
}

/// The smallest window the app keeps, with the sidebar open and the longest
/// labels and address it can show: the prompt and both of its buttons must lie
/// wholly inside the box they dim, on one row and not covering each other.
/// Adding the second button is what made this worth pinning — at 900×700 there
/// is room for a button to hang over the prompt's edge and still read as
/// placed, so the whole box is what this checks.
#[gpui::test]
fn both_buttons_fit_the_prompt_at_the_smallest_window(cx: &mut TestAppContext) {
    // `en-XA` accents every letter and doubles each vowel: the longest these
    // two labels get in any locale Sheprd ships.
    crate::i18n::show(&Pseudo::Accented.locale());
    let (view, cx) = cx.add_window_view(layout_tests::fixture_window);
    view.update(cx, |view, _| {
        // The fixture's sidebar is open, and the label runs past the 80
        // characters the prompt keeps of it.
        view.endpoints[0].label = "a-host-whose-name-is-as-long-as-it-gets".into();
        pending(
            view,
            Some(SshFailure::Tailscale(
                TailscaleCheck::from_address(&longest_address()).unwrap(),
            )),
            None,
        );
    });
    cx.run_until_parked();
    // What `window_state` clamps a window to, so no window is narrower.
    cx.simulate_resize(size(px(640.), px(400.)));
    draw(cx);
    let dim = drawn(cx, "tailscale-dim");
    let card = drawn(cx, "tailscale-prompt");
    assert!(
        fits(&card, &dim),
        "the prompt fits the box it dims: {card:?} hangs over {dim:?}"
    );
    let open = drawn(cx, "tailscale-open");
    let retry = drawn(cx, "tailscale-reconnect");
    for (name, button) in [("Open in browser", open), ("Reconnect now", retry)] {
        assert!(
            fits(&button, &card),
            "{name} fits wholly inside the prompt, not only its centre: {button:?} hangs over {card:?}"
        );
    }
    assert!(
        open.bottom() > retry.top() && retry.bottom() > open.top(),
        "the two buttons share one row: {open:?} and {retry:?}"
    );
    assert!(
        !open.intersects(&retry),
        "the two buttons do not cover each other: {open:?} meets {retry:?}"
    );
    crate::i18n::show(&Locale::FALLBACK);
}

/// The prompt dims the box the tabs fill and centres in it, not the window:
/// the status bar's own item for the same check stays outside the dimming, and
/// the terminal under the prompt stays inside it.
#[gpui::test]
fn the_prompt_dims_the_tabs_box_and_not_the_window(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(layout_tests::fixture_window);
    view.update(cx, |view, _| {
        pending(
            view,
            Some(SshFailure::Tailscale(
                TailscaleCheck::from_address(URL).unwrap(),
            )),
            None,
        );
    });
    cx.run_until_parked();
    cx.simulate_resize(size(px(900.), px(700.)));
    draw(cx);
    let dim = cx.debug_bounds("tailscale-dim").expect("the dim draws");
    let terminal = cx.debug_bounds("terminal").expect("a terminal to dim");
    let item = cx
        .debug_bounds("status-tailscale")
        .expect("the bar's own item for the same check");
    let card = cx
        .debug_bounds("tailscale-prompt")
        .expect("the prompt draws");
    assert!(
        dim.contains(&terminal.center()),
        "the dim must cover the terminal it replaces: {terminal:?} is not in {dim:?}"
    );
    assert!(
        !dim.contains(&item.center()),
        "the status bar's item for the same check stays legible: {item:?} is in {dim:?}"
    );
    assert!(
        !dim.intersects(&item),
        "no part of the status bar falls under the dimming: {item:?} meets {dim:?}"
    );
    assert!(
        dim.contains(&card.center()),
        "the prompt sits in the dimmed box: {card:?} is not in {dim:?}"
    );
    // Centred on the box, not on the window: a card the whole window centres
    // would still land inside this dim, so the centre itself is what is read.
    let off = card.center() - dim.center();
    assert!(
        off.x.abs() <= px(1.) && off.y.abs() <= px(1.),
        "the prompt is centred on the tabs box: {card:?} is {off:?} off the centre of {dim:?}"
    );
}
