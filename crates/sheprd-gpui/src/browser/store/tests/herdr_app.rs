use super::*;
use crate::core_terminals::panes::{Axis, Panes};
use crate::reorder::Beside;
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

/// A read listing `spaces`, each with every tab it lists shown.
fn herdr(spaces: &[HerdrSpace]) -> HerdrSpaces {
    HerdrSpaces {
        listed: (spaces.iter())
            .flat_map(|space| {
                std::iter::once(space.id.clone()).chain(space.tabs.iter().map(|tab| tab.id.clone()))
            })
            .collect(),
        spaces: spaces.to_vec(),
    }
}

fn shown(store: &Store, scope: &Scope) -> Vec<String> {
    store
        .kept_workspaces(scope)
        .map(|workspace| workspace.id.clone())
        .collect()
}

fn herdr_tab(store: &Store, name: &str) -> Option<TabId> {
    store
        .tabs()
        .find(|tab| tab.space.as_deref() == Some(herdr_app_id(name).as_str()))
        .map(|tab| tab.id)
}

#[test]
fn herdrs_spaces_follow_the_kept_workspaces_and_are_never_saved_or_shared() {
    let scope = Scope::endpoint("local");
    let mut store = Store::default();
    let kept = store
        .keep_workspace(&scope, "api", "/src/api", false)
        .unwrap();
    assert!(store.mirror_herdr_app(&scope, &herdr(&[space("web", &[("t-web", "t1")])])));
    // One kept after Herdr's spaces came still goes before them.
    let made = store
        .keep_workspace(&scope, "docs", "/src/docs", false)
        .unwrap();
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
fn the_documents_first_workspace_goes_before_herdrs_spaces() {
    let scope = Scope::endpoint("local");
    let mut store = Store::default();
    store.mirror_herdr_app(&scope, &herdr(&[space("web", &[("a", "t1")])]));
    let document = crate::browser::shared::View {
        workspaces: vec![sheprd_session::spaces::Workspace {
            id: "space-1".to_owned(),
            label: "api".to_owned(),
            custom: false,
            cwd: "/src/api".to_owned(),
        }],
        tabs: Vec::new(),
    };
    store.mirror_shared(&scope, &document, &Default::default(), |_| false);
    assert_eq!(
        shown(&store, &scope),
        ["space-1".to_owned(), herdr_app_id("web")]
    );
}

#[test]
fn a_tab_that_stays_keeps_its_id_and_panes_in_use_and_one_that_goes_ends_nothing() {
    let scope = Scope::endpoint("local");
    let mut store = Store::default();
    let mut web = space("web", &[("a", "t1"), ("b", "t2")]);
    web.tabs[0]
        .panes
        .split(&id("t1"), Axis::Row, id("t3"))
        .unwrap();
    store.mirror_herdr_app(&scope, &herdr(std::slice::from_ref(&web)));
    let a = herdr_tab(&store, "a").unwrap();
    let b = herdr_tab(&store, "b").unwrap();
    let zoomed = Location::CoreTerminal {
        panes: web.tabs[0].panes.clone(),
        observe: false,
        active: Some(id("t3")),
        zoomed: Some(id("t3")),
        name: None,
        names: Default::default(),
    };
    store.visited(a, Some(zoomed), None);
    // Herdr closes tab b: tab a keeps its id, pane in use, and zoom.
    web.tabs.truncate(1);
    assert!(store.mirror_herdr_app(&scope, &herdr(std::slice::from_ref(&web))));
    assert_eq!(herdr_tab(&store, "a"), Some(a));
    assert!(matches!(
        &store.get(a).unwrap().location,
        Some(Location::CoreTerminal { panes, active, zoomed, .. })
            if panes.count() == 2 && *active == Some(id("t3")) && *zoomed == Some(id("t3"))
    ));
    assert!(herdr_tab(&store, "b").is_none());
    assert!(
        store.dropped_shared(b),
        "no window ends a dropped tab's terminals"
    );
    assert!(!store.mirror_herdr_app(&scope, &herdr(&[web])), "unchanged");
}

#[test]
fn closing_herdrs_tab_or_space_hides_it_and_leaves_its_terminals_running() {
    let scope = Scope::endpoint("local");
    let mut store = Store::default();
    let spaces = [space("web", &[("a", "t1")]), space("api", &[("b", "t2")])];
    store.mirror_herdr_app(&scope, &herdr(&spaces));
    let a = herdr_tab(&store, "a").unwrap();
    let b = herdr_tab(&store, "b").unwrap();
    store.close(a).unwrap();
    let tabs = store.forget_kept(&scope, &herdr_app_id("api"));
    assert_eq!(tabs.len(), 1);
    assert!(store.take_ending().is_empty());
    // Every window takes them for dropped, so none ends their terminals.
    assert!(store.dropped_shared(a) && store.dropped_shared(b));
    // Hidden until Herdr drops them, however often it lists them again.
    store.mirror_herdr_app(&scope, &herdr(&spaces));
    assert_eq!(shown(&store, &scope), [herdr_app_id("web")]);
    assert!(herdr_tab(&store, "a").is_none());
    store.mirror_herdr_app(&scope, &herdr(&[]));
    store.mirror_herdr_app(&scope, &herdr(&spaces));
    assert_eq!(
        store.tabs().count(),
        2,
        "listed anew once Herdr dropped them"
    );
}

#[test]
fn a_hidden_tab_stays_hidden_while_the_app_holds_its_terminals() {
    let scope = Scope::endpoint("local");
    let mut store = Store::default();
    let listed = [space("web", &[("a", "t1")])];
    store.mirror_herdr_app(&scope, &herdr(&listed));
    store.close(herdr_tab(&store, "a").unwrap());
    // An app tab takes t1, so the read shows no tab a, though Herdr's
    // document still lists it.
    let mut held = herdr(&[space("web", &[])]);
    held.listed.insert(herdr_app_id("a"));
    store.mirror_herdr_app(&scope, &held);
    store.mirror_herdr_app(&scope, &herdr(&listed));
    assert!(herdr_tab(&store, "a").is_none());
}

#[test]
fn herdrs_spaces_and_tabs_are_renamed_and_arranged_in_herdr() {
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
    store.mirror_herdr_app(&scope, &herdr(&[space("web", &[("a", "t1"), ("b", "t2")])]));
    let web = herdr_app_id("web");
    let a = herdr_tab(&store, "a").unwrap();
    let b = herdr_tab(&store, "b").unwrap();
    assert!(!store.rename_kept(&scope, &web, "mine now"));
    assert!(!store.follow_kept_folder(&scope, &web, "/elsewhere"));
    assert!(!store.move_kept(&scope, std::slice::from_ref(&web), Some(&kept)));
    assert!(!store.move_kept(&scope, std::slice::from_ref(&kept), Some(&web)));
    assert!(!store.move_to_workspace(mine, &web));
    assert!(!store.move_to_workspace(a, &kept));
    assert!(!store.move_tab(b, Beside::Before(a)));
    assert!(!store.move_tab(mine, Beside::After(a)));
}
