use super::*;

#[gpui::test]
fn next_and_back_walk_the_chapters_and_finishing_closes(cx: &mut gpui::TestAppContext) {
    let mut tour = opened(Chapter::Welcome, cx);
    tour.back();
    assert_eq!(tour.stage(), Some(Stage::Deck(Chapter::Welcome)));
    for chapter in &Chapter::ALL[1..] {
        tour.next();
        assert_eq!(tour.stage(), Some(Stage::Deck(*chapter)));
    }
    tour.back();
    assert_eq!(tour.stage(), Some(Stage::Deck(Chapter::Phone)));
    tour.go_to(Chapter::MakeItYours);
    tour.next();
    assert!(!tour.is_open());
    // It is drawn until it has faded, then gone.
    assert_eq!(tour.stage(), Some(Stage::Deck(Chapter::MakeItYours)));
    assert_eq!(tour.shown(), 0.);
    assert_eq!(tour.stage(), None);
    // A closed tour ignores the deck's buttons.
    tour.next();
    tour.go_to(Chapter::Chats);
    tour.show_me();
    assert_eq!(tour.stage(), None);
}

#[gpui::test]
fn show_me_lights_the_chapter_then_the_deck_comes_back(cx: &mut gpui::TestAppContext) {
    for chapter in Chapter::ALL {
        let mut tour = opened(*chapter, cx);
        tour.show_me();
        let Some(spot) = Spot::of(*chapter) else {
            assert_eq!(tour.stage(), Some(Stage::Deck(*chapter)));
            continue;
        };
        assert_eq!(tour.stage(), Some(Stage::Spot(*chapter, spot)));
        // Back returns to the same chapter; Continue goes on to the next.
        tour.back();
        assert_eq!(tour.stage(), Some(Stage::Deck(*chapter)));
        tour.show_me();
        tour.next();
        let next = Chapter::ALL[chapter.index() + 1];
        assert_eq!(tour.stage(), Some(Stage::Deck(next)));
    }
}

#[test]
fn every_chapter_and_spot_has_words() {
    for chapter in Chapter::ALL {
        let text = Text::chapter(*chapter);
        for part in [&text.name, &text.title, &text.body, &text.hint] {
            assert!(!part.trim().is_empty(), "{chapter:?}");
        }
        if let Some(spot) = Spot::of(*chapter) {
            let text = Text::spot(spot);
            assert!(!text.title.is_empty() && !text.body.is_empty(), "{spot:?}");
        }
    }
}

#[gpui::test]
fn each_chapter_opens_at_the_top_of_its_words(cx: &mut gpui::TestAppContext) {
    let mut tour = opened(Chapter::Workspaces, cx);
    let down = point(px(0.), px(-120.));
    let top = gpui::Point::default();
    for step in [Tour::next, Tour::back] {
        tour.page.set_offset(down);
        step(&mut tour);
        assert_eq!(tour.page.offset(), top);
    }
    tour.page.set_offset(down);
    tour.go_to(Chapter::Phone);
    assert_eq!(tour.page.offset(), top);
    // Back from a spotlight shows the same chapter, from the top too.
    tour.go_to(Chapter::Chats);
    tour.show_me();
    tour.page.set_offset(down);
    tour.back();
    assert_eq!(tour.page.offset(), top);
}
