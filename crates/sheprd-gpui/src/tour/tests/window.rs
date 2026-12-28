use super::*;
use crate::{
    RunCommand, controls::Command, sidebar::layout_tests::fixture_window, window::SheprdWindow,
};
use gpui::{Entity, Modifiers, VisualTestContext};

fn window(
    width: f32,
    cx: &mut gpui::TestAppContext,
) -> (Entity<SheprdWindow>, &mut VisualTestContext) {
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = fixture_window(window, cx);
        view.config.features.onboarding_tour = true;
        view
    });
    cx.simulate_resize(size(px(width), px(700.)));
    cx.update(|window, cx| window.draw(cx).clear(cx));
    (view, cx)
}

fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| window.draw(cx).clear(cx));
}

fn stage(view: &Entity<SheprdWindow>, cx: &mut VisualTestContext) -> Option<Stage> {
    view.read_with(cx, |view, _| {
        view.tour.stage().filter(|_| view.tour.is_open())
    })
}

fn click(selector: &'static str, cx: &mut VisualTestContext) {
    let bounds = cx.debug_bounds(selector).unwrap();
    cx.simulate_click(bounds.center(), Modifiers::default());
    draw(cx);
}

#[gpui::test]
fn take_the_tour_opens_the_deck_and_its_buttons_walk_it(cx: &mut gpui::TestAppContext) {
    let (view, cx) = window(1000., cx);
    cx.update(|window, cx| view.update(cx, |view, cx| view.command(Command::TakeTour, window, cx)));
    draw(cx);
    assert_eq!(stage(&view, cx), Some(Stage::Deck(Chapter::Welcome)));
    let deck = cx.debug_bounds("tour-deck").unwrap();
    for part in ["tour-chapters", "tour-title", "tour-next", "tour-skip"] {
        let bounds = cx.debug_bounds(part).unwrap();
        assert!(deck.contains(&bounds.origin), "{part}");
    }
    assert!(cx.debug_bounds("tour-back").is_none());
    click("tour-next", cx);
    assert_eq!(stage(&view, cx), Some(Stage::Deck(Chapter::Workspaces)));
    click("tour-back", cx);
    assert_eq!(stage(&view, cx), Some(Stage::Deck(Chapter::Welcome)));
    click("tour-chapter-pull-requests", cx);
    assert_eq!(stage(&view, cx), Some(Stage::Deck(Chapter::PullRequests)));
    // The keyboard is the tour's while it shows.
    cx.simulate_keystrokes("right");
    assert_eq!(stage(&view, cx), Some(Stage::Deck(Chapter::Machines)));
    cx.simulate_keystrokes("left enter");
    assert_eq!(stage(&view, cx), Some(Stage::Deck(Chapter::Machines)));
    click("tour-skip", cx);
    assert_eq!(stage(&view, cx), None);
    cx.update(|window, cx| {
        view.read_with(cx, |view, _| assert!(view.focus.is_focused(window)));
    });
}

#[gpui::test]
fn show_me_lights_the_sidebar_then_continues(cx: &mut gpui::TestAppContext) {
    let (view, cx) = window(1000., cx);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.open_tour(Chapter::Workspaces, window, cx)
        })
    });
    draw(cx);
    click("tour-show-me", cx);
    assert_eq!(
        stage(&view, cx),
        Some(Stage::Spot(Chapter::Workspaces, Spot::Sidebar))
    );
    draw(cx);
    let ring = cx.debug_bounds("tour-ring").unwrap();
    let sidebar = view
        .read_with(cx, |view, _| view.tour_chrome())
        .and_then(|chrome| chrome.area(Spot::Sidebar))
        .unwrap();
    assert!(sidebar.contains(&ring.origin) && ring.size.width < sidebar.size.width);
    let bubble = cx.debug_bounds("tour-bubble").unwrap();
    assert!(bubble.left() >= sidebar.right(), "{bubble:?} {sidebar:?}");
    // Escape goes back to the deck, not out of the tour.
    cx.simulate_keystrokes("escape");
    assert_eq!(stage(&view, cx), Some(Stage::Deck(Chapter::Workspaces)));
    cx.simulate_keystrokes("shift-enter");
    draw(cx);
    click("tour-continue", cx);
    assert_eq!(stage(&view, cx), Some(Stage::Deck(Chapter::Chats)));
    cx.simulate_keystrokes("escape");
    assert_eq!(stage(&view, cx), None);
}

#[gpui::test]
fn a_narrow_window_keeps_the_deck_inside_it(cx: &mut gpui::TestAppContext) {
    let (view, cx) = window(420., cx);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| view.open_tour(Chapter::Welcome, window, cx))
    });
    draw(cx);
    let deck = cx.debug_bounds("tour-deck").unwrap();
    assert!(
        deck.left() >= px(0.) && deck.right() <= px(420.),
        "{deck:?}"
    );
    assert!(cx.debug_bounds("tour-chapters").is_none());
    assert!(cx.debug_bounds("tour-next").unwrap().right() <= deck.right());
}

#[gpui::test]
fn the_first_run_offers_the_tour_once_and_saves_it(cx: &mut gpui::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tour.json");
    cx.update(|cx| Offer::unasked(Some(path.clone())).install(cx));
    let (view, cx) = window(1000., cx);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.active = true;
            view.tick_tour(window, cx);
        })
    });
    cx.run_until_parked();
    assert_eq!(stage(&view, cx), Some(Stage::Deck(Chapter::Welcome)));
    let saved = std::fs::read_to_string(&path).unwrap();
    assert_eq!(saved.trim(), r#"{"offered":true}"#);
    cx.simulate_keystrokes("escape");
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.tour.shown();
            view.tick_tour(window, cx);
        })
    });
    assert_eq!(stage(&view, cx), None);
}

#[test]
fn help_offers_the_tour_only_when_enabled_in_labs() {
    let has_tour = |config: &crate::config::Config| {
        let menus = crate::menus(config);
        let help = menus
            .iter()
            .find(|menu| menu.name.as_ref() == "Help")
            .unwrap();
        help.items.iter().any(|item| {
            matches!(
                item,
                gpui::MenuItem::Action { action, .. } if action.partial_eq(&RunCommand {
                    command: Command::TakeTour,
                })
            )
        })
    };
    let off = crate::config::Config::default();
    assert!(!has_tour(&off));
    let mut on = off.clone();
    on.features.onboarding_tour = true;
    assert!(has_tour(&on));
    assert!(crate::menus::changed(&off, &on));
}

#[gpui::test]
fn the_other_first_run_offers_wait_for_the_tour(cx: &mut gpui::TestAppContext) {
    let (view, cx) = window(1000., cx);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.active = true;
            view.open_tour(Chapter::Welcome, window, cx);
            // Neither offer claims the window while the tour shows.
            view.offer_browser_skill(window, cx);
            view.offer_app_rename(window, cx);
            assert_eq!(view.menu.page, None);
            assert!(view.tour.is_open());
        })
    });
}

#[gpui::test]
fn opening_the_tour_by_hand_spends_the_first_run_offer(cx: &mut gpui::TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tour.json");
    cx.update(|cx| Offer::unasked(Some(path.clone())).install(cx));
    let (view, cx) = window(1000., cx);
    cx.update(|window, cx| view.update(cx, |view, cx| view.command(Command::TakeTour, window, cx)));
    cx.run_until_parked();
    assert!(path.exists());
    cx.simulate_keystrokes("escape");
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.active = true;
            view.tour.shown();
            view.tick_tour(window, cx);
        })
    });
    assert_eq!(stage(&view, cx), None);
}

#[gpui::test]
fn the_tour_is_drawn_until_its_fade_ends_and_waits_behind_menus(cx: &mut gpui::TestAppContext) {
    let (view, cx) = window(1000., cx);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| view.open_tour(Chapter::Welcome, window, cx))
    });
    assert!(view.read_with(cx, |view, _| view.tour_drawn()));
    view.update(cx, |view, _| {
        view.menu.page = Some(crate::menu::Page::About)
    });
    assert!(view.read_with(cx, |view, _| !view.tour_drawn()));
    view.update(cx, |view, _| {
        view.menu.page = None;
        view.tour.close();
    });
    // Still fading: drawn, so native pages stay hidden under it.
    assert!(view.read_with(cx, |view, _| view.tour_drawn()));
    draw(cx);
    assert!(view.read_with(cx, |view, _| !view.tour_drawn()));
}

#[gpui::test]
fn large_interface_text_scrolls_the_page_and_keeps_every_button(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = fixture_window(window, cx);
        view.config.features.onboarding_tour = true;
        view.config.ui.size = 32.;
        view
    });
    for (width, height) in [(1400., 900.), (700., 500.)] {
        cx.simulate_resize(size(px(width), px(height)));
        draw(cx);
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.open_tour(Chapter::Worktrees, window, cx)
            })
        });
        draw(cx);
        let deck = cx.debug_bounds("tour-deck").unwrap();
        assert!(
            deck.right() <= px(width) && deck.bottom() <= px(height),
            "{deck:?}"
        );
        let page = cx.debug_bounds("tour-page").unwrap();
        let footer = cx.debug_bounds("tour-footer").unwrap();
        // The words scroll between a header and a footer that stay inside.
        assert!(page.top() >= deck.top() && page.bottom() <= footer.top());
        assert!(footer.bottom() <= deck.bottom(), "{footer:?} {deck:?}");
        for button in ["tour-back", "tour-next"] {
            let bounds = cx.debug_bounds(button).unwrap();
            assert!(
                bounds.left() >= deck.left()
                    && bounds.right() <= deck.right()
                    && bounds.bottom() <= deck.bottom(),
                "{button}: {bounds:?} in {deck:?}"
            );
        }
        cx.simulate_keystrokes("escape");
        draw(cx);
    }
}

#[gpui::test]
fn the_spotlight_bubble_fits_the_window_at_large_text(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = fixture_window(window, cx);
        view.config.features.onboarding_tour = true;
        view.config.ui.size = 48.;
        view
    });
    for (width, height) in [(1400., 900.), (900., 420.)] {
        cx.simulate_resize(size(px(width), px(height)));
        draw(cx);
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.open_tour(Chapter::Workspaces, window, cx);
                view.tour.show_me();
            })
        });
        // The first frame places it from an estimate, the next from its size.
        draw(cx);
        draw(cx);
        assert_eq!(
            stage(&view, cx),
            Some(Stage::Spot(Chapter::Workspaces, Spot::Sidebar))
        );
        let bubble = cx.debug_bounds("tour-bubble").unwrap();
        assert!(
            bubble.left() >= px(0.)
                && bubble.top() >= px(0.)
                && bubble.right() <= px(width)
                && bubble.bottom() <= px(height),
            "{bubble:?} in {width}x{height}"
        );
        let text = cx.debug_bounds("tour-bubble-text").unwrap();
        let footer = cx.debug_bounds("tour-bubble-footer").unwrap();
        assert!(text.bottom() <= footer.top() && footer.bottom() <= bubble.bottom());
        for control in ["tour-end", "tour-continue"] {
            let bounds = cx.debug_bounds(control).unwrap();
            assert!(
                bounds.right() <= bubble.right() && bounds.bottom() <= bubble.bottom(),
                "{control}: {bounds:?} in {bubble:?}"
            );
        }
        cx.simulate_keystrokes("escape escape");
        draw(cx);
    }
}

#[gpui::test]
fn show_me_ignores_a_hidden_part_and_does_not_keep_redrawing(cx: &mut gpui::TestAppContext) {
    let (view, cx) = window(1000., cx);
    view.update(cx, |view, cx| {
        view.status_bar_visible = false;
        cx.notify();
    });
    draw(cx);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| view.open_tour(Chapter::Machines, window, cx))
    });
    draw(cx);
    // The status bar is hidden: no button, and Shift-Enter does nothing.
    assert!(cx.debug_bounds("tour-show-me").is_none());
    cx.simulate_keystrokes("shift-enter");
    assert_eq!(stage(&view, cx), Some(Stage::Deck(Chapter::Machines)));
    // A spot whose part went away shows the deck and asks for no frames.
    view.update(cx, |view, _| view.tour.show_me());
    draw(cx);
    draw(cx);
    assert!(cx.debug_bounds("tour-bubble").is_none());
    assert!(cx.debug_bounds("tour-deck").is_some());
    view.read_with(cx, |view, _| {
        let stage = view.tour.stage().unwrap();
        assert!(matches!(stage, Stage::Spot(..)));
        assert!(!view.bubble_unmeasured(stage));
    });
}

#[gpui::test]
fn the_tour_never_covers_an_agents_card(cx: &mut gpui::TestAppContext) {
    use crate::agent_interactions::{
        BlockDirective, ChatEntrySync, InteractionStore, Presence, parse,
    };
    use crate::chat::prepared::interactions::InteractionOrigin;
    let (view, cx) = window(1000., cx);
    // The tour is open when an agent asks for a one-time code.
    cx.update(|window, cx| {
        view.update(cx, |view, cx| view.open_tour(Chapter::Welcome, window, cx))
    });
    draw(cx);
    assert!(view.read_with(cx, |view, _| view.tour_drawn()));
    let card = parse::parse_block(BlockDirective::Urgent, "Enter the code", "From your phone");
    cx.update(|window, cx| {
        let id = window.window_handle().window_id();
        let store = InteractionStore::global(cx);
        store.update(cx, |store, _| {
            assert!(store.begin_pane_sync("p1", 1));
            assert!(store.sync_chat_entry(ChatEntrySync {
                window_id: id,
                endpoint_id: "local",
                pane_id: "p1",
                agent_label: "Claude",
                workspace_label: "repo",
                workspace_root: None,
                entry_id: sheprd_chat_protocol::EntryId(2),
                revision: 1,
                origin: InteractionOrigin::Live,
                presence: Presence::OtherApp,
                interactions: &[card],
                cues: &[],
                now: std::time::Instant::now(),
                volume: 0,
                window_modals_enabled: true,
                global_modals_enabled: true,
                progress_pill_enabled: true,
            }));
        });
    });
    draw(cx);
    // The tour steps aside, and native pages are not held back for it.
    assert!(cx.debug_bounds("tour").is_none());
    assert!(view.read_with(cx, |view, _| !view.tour_drawn()));
    // Nor can anything open it over the card, by hand or by `ui tour`.
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            assert!(view.agent_interaction_shown(window, cx));
            assert!(!view.open_tour(Chapter::Chats, window, cx));
        })
    });
}

#[gpui::test]
fn closing_gives_the_keyboard_back_to_what_held_it(cx: &mut gpui::TestAppContext) {
    let (view, cx) = window(1000., cx);
    // Something of its own holds the keyboard, as a Herdr 2 pane does.
    let pane = cx.update(|_, cx| cx.focus_handle());
    cx.update(|window, cx| {
        window.focus(&pane, cx);
        view.update(cx, |view, cx| view.open_tour(Chapter::Welcome, window, cx));
    });
    draw(cx);
    cx.update(|window, cx| {
        assert!(view.read(cx).tour.focus.is_focused(window));
    });
    click("tour-skip", cx);
    cx.update(|window, _| assert!(pane.is_focused(window)));
    // With nothing held before, the window's own terminal takes it.
    cx.update(|window, cx| {
        window.blur(cx);
        view.update(cx, |view, cx| view.open_tour(Chapter::Welcome, window, cx));
    });
    draw(cx);
    cx.simulate_keystrokes("escape");
    cx.update(|window, cx| assert!(view.read(cx).focus.is_focused(window)));
}
