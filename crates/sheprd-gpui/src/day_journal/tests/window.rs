use super::*;
use crate::{
    SheprdWindow,
    browser::{Location, Store},
    sidebar::ActivityPanel,
    titlebar::tests::header_window,
};
use gpui::{Entity, TestAppContext, VisualTestContext};

fn look(view: &Entity<SheprdWindow>, cx: &mut VisualTestContext) -> Look {
    cx.update(|window, cx| view.read(cx).day_look(window, cx))
}

fn setup(cx: &mut TestAppContext) -> (Entity<SheprdWindow>, &mut VisualTestContext) {
    let (view, cx) = cx.add_window_view(header_window);
    cx.update(|_, cx| {
        if !cx.has_global::<Store>() {
            cx.set_global(Store::default());
        }
        view.update(cx, |view, _| {
            view.config.sidebar_style.activity_bar = true;
        });
    });
    (view, cx)
}

#[gpui::test]
fn a_section_is_a_place_by_its_name(cx: &mut TestAppContext) {
    let (view, cx) = setup(cx);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.show_activity_panel(ActivityPanel::Usage, window, cx);
        });
    });
    let place = look(&view, cx).place.unwrap();
    assert_eq!(place.shows, "section");
    assert_eq!(place.name.as_deref(), Some("usage"));
}

#[gpui::test]
fn a_web_tab_is_a_place_without_its_address(cx: &mut TestAppContext) {
    let (view, cx) = setup(cx);
    let before = look(&view, cx).place;
    let url = "https://private.example/secret?token=abc";
    let tab = cx.update(|window, cx| {
        let (scope, workspace) = view.read(cx).browser_key().unwrap();
        let location = Location::Web {
            url: crate::browser::WebUrl::try_from(url).unwrap(),
        };
        let tab = cx
            .global_mut::<Store>()
            .open(scope, &workspace, Some(location), None)
            .unwrap();
        view.update(cx, |view, cx| {
            view.show_browser_tab_in(None, tab, window, cx);
        });
        tab
    });
    let look = look(&view, cx);
    let place = look.place.unwrap();
    assert_ne!(Some(&place), before.as_ref());
    assert_eq!(place.shows, "web");
    assert_eq!(place.tab, Some(u64::from(tab).to_string()));
    assert!(place.workspace.is_some() && place.host.is_some());
    assert!(!format!("{place:?}").contains("private.example"));
    assert_eq!(look.view.groups[0].tab, place.tab);
}
