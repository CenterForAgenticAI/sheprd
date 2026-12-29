//! A chat no one named shows its first prompt rather than the tab label
//! Herdr fills in; a name the pane or its agent set still wins.

use super::*;
use crate::control::pull_requests::PullRequests;
use model::{Home, Sources};

fn title(named: bool, first_prompt: Option<&str>) -> String {
    title_over("Tab 2", named, first_prompt)
}

fn title_over(tab: &str, named: bool, first_prompt: Option<&str>) -> String {
    let mut layout = layout(EndpointId::random());
    layout.workspaces[0].chats[0].title = tab.into();
    layout.workspaces[0].chats[0].named = named;
    let parent = EndpointId::random();
    let summary = Summary {
        creator: Some(parent.chat_target()),
        coordinator: Some(EndpointId::random().chat_target()),
        managed: true,
        first_prompt: first_prompt.map(str::to_owned),
        last_prompt: first_prompt.map(|_| "Now the logout".to_owned()),
        ..Summary::default()
    };
    let home = Home::project(Sources {
        labels: &Default::default(),
        checkouts: &Default::default(),
        recognized: &Default::default(),
        computer: "Studio",
        favorites: &Default::default(),
        fingerprint: "FP",
        layout: &layout,
        load: None,
        summaries: [("p1".to_owned(), summary)].into(),
        pull_requests: &PullRequests::default(),
        shortcuts_ms: 0,
        tags: Default::default(),
        version: "20261115.1",
        unread: &Default::default(),
        waiting: 0,
    });
    let row = &home.workspaces[0].chats[0];
    let key = crate::web::labels::chat_key(parent.as_str());
    assert_eq!(row.creator, Some(crate::web::labels::target_id(&key)));
    assert_eq!(row.coordinator, None);
    assert!(row.managed);
    row.title.clone()
}

#[test]
fn the_first_prompt_replaces_a_stand_in_title() {
    assert_eq!(title(false, Some("Fix the login")), "Fix the login");
    assert_eq!(title(false, None), "Tab 2");
}

#[test]
fn a_set_title_beats_the_first_prompt() {
    assert_eq!(title(true, Some("Fix the login")), "Tab 2");
}

/// Chat programs before updates left titles alone named the tab after them.
#[test]
fn a_title_an_update_gave_yields_to_the_persons_latest_prompt() {
    let tab = "Automatic update from Sheprd about\u{2026}";
    assert_eq!(
        title_over(tab, true, Some("Fix the login")),
        "Now the logout"
    );
    assert_eq!(title_over(tab, true, None), tab);
}

/// A creator resumed in another program listens under another target; its
/// thread says which chat it is now, and its title names it once closed.
#[test]
fn a_resumed_creator_is_found_by_its_thread() {
    use sheprd_chat_protocol::thread::{CreatorThread, ThreadId};
    let id = ThreadId::random();
    let mut layout = layout(EndpointId::random());
    let resumed = EndpointId::random();
    let mut parent = layout.workspaces[0].chats[0].clone();
    parent.pane = "parent".into();
    parent.endpoint = resumed.clone();
    layout.workspaces[0].chats.push(parent);
    let gone = EndpointId::random().chat_target();
    let row = |holds: ThreadId| {
        let child = Summary {
            creator: Some(gone.clone()),
            creator_thread: Some(CreatorThread {
                id,
                title: Some("Plan the release".into()),
            }),
            ..Summary::default()
        };
        let parent = Summary {
            thread_id: Some(holds),
            ..Summary::default()
        };
        let home = Home::project(Sources {
            labels: &Default::default(),
            checkouts: &Default::default(),
            recognized: &Default::default(),
            computer: "Studio",
            favorites: &Default::default(),
            fingerprint: "FP",
            layout: &layout,
            load: None,
            summaries: [("p1".to_owned(), child), ("parent".to_owned(), parent)].into(),
            pull_requests: &PullRequests::default(),
            shortcuts_ms: 0,
            tags: Default::default(),
            version: "20261115.1",
            unread: &Default::default(),
            waiting: 0,
        });
        home.workspaces[0].chats[0].clone()
    };
    assert_eq!(row(id).creator, Some(resumed.chat_target()));
    let closed = row(ThreadId::random());
    assert_eq!(closed.creator, Some(gone.clone()));
    assert_eq!(closed.creator_title.as_deref(), Some("Plan the release"));
}
