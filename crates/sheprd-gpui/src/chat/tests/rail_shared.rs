//! The rail's Shared here section: what this chat sent, and no other, with
//! a way to the Library narrowed to it.

use super::{
    overlay::{attach_with, open},
    *,
};
use crate::{library::service::Service, sidebar::ActivityPanel};
use gpui::{Modifiers, TestAppContext};
use sheprd_chat_protocol::thread::{Thread, ThreadId};
use sheprd_client::ConnectTarget;
use sheprd_library::{Host, Library};

#[gpui::test]
fn a_chat_lists_what_it_sent_and_opens_the_library_on_it(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library").join("library.sqlite3");
    let id = ThreadId::random();
    let mut library = Library::open(&path).unwrap();
    for (index, mut new) in crate::library::sample::items(&[]).into_iter().enumerate() {
        if index < 5 {
            new.source.session = id.to_string();
        }
        library.record(&Host::default(), new).unwrap();
    }
    cx.update(|cx| cx.set_global(Service::new(path)));

    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    view.update(cx, |view, _| view.config.sidebar_style.activity_bar = true);
    let program = Program::new();
    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Idle;
    transcript.entries = vec![agent(1, "Here they are.")];
    transcript.thread = Some(Thread::new(id, sheprd_chat_protocol::Agent::Claude));
    let snapshot = ServerMessage::Snapshot {
        cursor: cursor(1, 0),
        transcript: Box::new(transcript),
    };
    let _stream = attach_with(&view, &program, snapshot, cx);
    assert!(cx.debug_bounds("chat-rail-shared").is_none());
    view.update(cx, |view, cx| view.poll_library(cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("chat-rail-shared").is_some());

    let all = cx.debug_bounds("chat-rail-shared-all").unwrap();
    cx.simulate_click(all.center(), Modifiers::default());
    cx.run_until_parked();
    view.read_with(cx, |view, _| {
        assert_eq!(view.activity_section(), Some(ActivityPanel::Library));
        let page = view.library.page.as_ref().unwrap();
        assert_eq!(page.filter.session, Some(id.to_string()));
        assert_eq!(page.items().len(), 5);
    });
}
