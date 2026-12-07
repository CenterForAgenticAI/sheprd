use super::*;
use crate::config::preferences::Preference;
use crate::settings_window::controls::preferences::PreferenceIo;
use gpui::{px, size};
use std::sync::{Arc, Mutex};

#[gpui::test]
fn auto_pull_row_toggles_is_searchable_and_tracks_modified_state(cx: &mut TestAppContext) {
    let hits = catalog::search("pull remote git");
    assert!(hits.iter().any(|&index| {
        catalog::CATALOG[index].id == "general-auto-pull"
            && catalog::CATALOG[index].section == Section::General
    }));

    let (view, cx) = cx.add_window_view(skill_fixture);
    cx.simulate_resize(size(px(960.), px(2200.)));
    let edits = Arc::new(Mutex::new(Vec::new()));
    let captured = edits.clone();
    view.update(cx, |view, cx| {
        view.controls.preference_io = Some(PreferenceIo::recording(move |edit| {
            captured.lock().unwrap().push(edit);
        }));
        view.section = Section::General;
        assert!(!view.config.auto_pull);
        assert!(!view.is_modified("general-auto-pull"));
        cx.notify();
    });
    cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
    let toggle = cx
        .debug_bounds("general-auto-pull-toggle")
        .unwrap()
        .center();
    cx.simulate_click(toggle, Default::default());
    cx.run_until_parked();
    assert_eq!(
        edits.lock().unwrap().pop(),
        Some(Preference::AutoPull(true))
    );

    // Modified filter and inline search toggle both recognize `auto_pull`.
    view.update(cx, |view, cx| {
        view.config.auto_pull = true;
        assert!(view.is_modified("general-auto-pull"));
        view.set_search_query("pull remote git", cx);
    });
    cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
    let inline = cx
        .debug_bounds("search-inline-general-auto-pull")
        .unwrap()
        .center();
    cx.simulate_click(inline, Default::default());
    cx.run_until_parked();
    assert_eq!(
        edits.lock().unwrap().pop(),
        Some(Preference::AutoPull(false))
    );
}
