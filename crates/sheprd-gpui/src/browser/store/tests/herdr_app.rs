use super::*;
use crate::core_terminals::panes::{Axis, Panes};
use sheprd_backend::TerminalId;

fn id(name: &str) -> TerminalId {
    TerminalId::new(name).unwrap()
}

fn space(name: &str, tabs: &[(&str, &str)]) -> HerdrSpace {
    HerdrSpace {
        id: herdr_app_id(name),
        label: name.to_owned(),
        custom: true,
        cwd: format!("/src/{name}"),
        tabs: tabs
            .iter()
            .map(|(tab, terminal)| HerdrTab {
                id: herdr_app_id(tab),
                name: None,
                panes: Panes::single(id(terminal)),
            })
            .collect(),
    }
}

fn shown(store: &Store, scope: &Scope) -> Vec<String> {
    store
        .kept_workspaces(scope)
        .map(|workspace| workspace.id.clone())
        .collect()
}

#[test]
fn herdrs_spaces_follow_the_kept_workspaces_and_are_never_saved_or_shared() {
    let scope = Scope::endpoint("local");
    let mut store = Store::default();
    let kept = store
        .keep_workspace(&scope, "api", "/src/api", false)
        .unwrap();
    assert!(store.mirror_herdr_app(&scope, &[space("web", &[("t-web", "t1")])]));
    let made = store
        .keep_workspace(&scope, "docs", "/src/docs", false)
        .unwrap();
    // A later read puts Herdr's back after every kept workspace.
    store.mirror_herdr_app(&scope, &[]);
    assert!(store.mirror_herdr_app(&scope, &[space("web", &[("t-web", "t1")])]));
    assert_eq!(shown(&store, &scope), [kept, made, herdr_app_id("web")]);

    let saved = store.saved();
    assert!(saved.workspaces.iter().all(|w| !is_herdr_app(&w.id)));
    assert!(saved.tabs.iter().all(|tab| !tab.is_herdr_app()));
    let view = store.shared_view(&scope);
    assert!(view.workspaces.iter().all(|w| !is_herdr_app(&w.id)));
    assert!(!store.unnamed_shared_tabs(&scope));
    // Herdr's spaces take none of the room the app keeps workspaces in.
    assert_eq!(
        store.kept_room(),
        crate::browser::store::kept::MAX_WORKSPACES - 2
    );
}

#[test]
fn a_tab_that_stays_keeps_its_id_and_pane_and_one_that_goes_ends_nothing() {
    let scope = Scope::endpoint("local");
    let mut store = Store::default();
    store.mirror_herdr_app(&scope, &[space("web", &[("a", "t1"), ("b", "t2")])]);
    let tab = |store: &Store, name: &str| {
        store
            .tabs()
            .find(|tab| tab.space.as_deref() == Some(herdr_app_id(name).as_str()))
            .map(|tab| tab.id)
    };
    let a = tab(&store, "a").unwrap();
    let b = tab(&store, "b").unwrap();
    let mut split = space("web", &[("a", "t1")]);
    split.tabs[0]
        .panes
        .split(&id("t1"), Axis::Row, id("t3"))
        .unwrap();
    assert!(store.mirror_herdr_app(&scope, &[split.clone()]));
    assert_eq!(tab(&store, "a"), Some(a));
    assert!(matches!(
        &store.get(a).unwrap().location,
        Some(Location::CoreTerminal { panes, .. }) if panes.count() == 2
    ));
    assert!(tab(&store, "b").is_none());
    assert!(
        store.dropped_shared(b),
        "no window ends a dropped tab's terminals"
    );
    assert!(!store.mirror_herdr_app(&scope, &[split]), "unchanged");
}

#[test]
fn closing_herdrs_tab_or_space_hides_it_and_leaves_its_terminals_running() {
    let scope = Scope::endpoint("local");
    let mut store = Store::default();
    let spaces = [space("web", &[("a", "t1")]), space("api", &[("b", "t2")])];
    store.mirror_herdr_app(&scope, &spaces);
    let a = store
        .in_workspace(&scope, &herdr_app_id("web"))
        .next()
        .unwrap()
        .id;
    store.close(a).unwrap();
    assert!(store.take_ending().is_empty());
    let tabs = store.forget_kept(&scope, &herdr_app_id("api"));
    assert_eq!(tabs.len(), 1);
    assert!(store.take_ending().is_empty());
    // Hidden until Herdr drops them, however often it lists them again.
    store.mirror_herdr_app(&scope, &spaces);
    assert_eq!(shown(&store, &scope), [herdr_app_id("web")]);
    assert_eq!(store.in_workspace(&scope, &herdr_app_id("web")).count(), 0);
    store.mirror_herdr_app(&scope, &[]);
    store.mirror_herdr_app(&scope, &spaces);
    assert_eq!(
        store.tabs().count(),
        2,
        "listed anew once Herdr dropped them"
    );
}

#[test]
fn herdrs_spaces_are_renamed_moved_and_filled_in_herdr() {
    let scope = Scope::endpoint("local");
    let mut store = Store::default();
    let kept = store
        .keep_workspace(&scope, "api", "/src/api", false)
        .unwrap();
    let mine = store
        .open(
            scope.clone(),
            &kept,
            Some(Location::core_terminal(Panes::single(id("t9")), false)),
            None,
        )
        .unwrap();
    store.mirror_herdr_app(&scope, &[space("web", &[("a", "t1")])]);
    let web = herdr_app_id("web");
    let theirs = store.in_workspace(&scope, &web).next().unwrap().id;
    assert!(!store.rename_kept(&scope, &web, "mine now"));
    assert!(!store.follow_kept_folder(&scope, &web, "/elsewhere"));
    assert!(!store.move_kept(&scope, std::slice::from_ref(&web), Some(&kept)));
    assert!(!store.move_kept(&scope, std::slice::from_ref(&kept), Some(&web)));
    assert!(!store.move_to_workspace(mine, &web));
    assert!(!store.move_to_workspace(theirs, &kept));
}
