use super::*;
use crate::control::protocol::{Call, Caller, chat::Reply};
use std::cell::{Cell, RefCell};

const ID: &str = "0123456789abcdef0123456789abcdef";

fn new_chat() -> ChatOp {
    ChatOp::New {
        model: None,
        agent: None,
        pane: None,
        prompt: Some("Review it".into()),
        no_push: false,
    }
}

fn chat(op: ChatOp) -> Request {
    Request::Chat(Call {
        caller: Caller::default(),
        op,
    })
}

/// A terminal's labels, with a window that acts on each read.
struct Fake<F> {
    labels: RefCell<BTreeMap<String, String>>,
    writes: Cell<usize>,
    window: F,
}

impl<F: Fn(&mut BTreeMap<String, String>)> Fake<F> {
    fn new(window: F) -> Self {
        Self {
            labels: RefCell::default(),
            writes: Cell::new(0),
            window,
        }
    }
}

impl<F: Fn(&mut BTreeMap<String, String>)> Labels for Fake<F> {
    fn set(&self, labels: &BTreeMap<&str, &str>) -> crate::Result<BTreeMap<String, String>> {
        self.writes.set(self.writes.get() + 1);
        let mut held = self.labels.borrow_mut();
        for (name, value) in labels {
            if value.is_empty() {
                held.remove(*name);
            } else {
                held.insert((*name).into(), (*value).into());
            }
        }
        Ok(held.clone())
    }

    fn read(&self) -> crate::Result<Option<BTreeMap<String, String>>> {
        (self.window)(&mut self.labels.borrow_mut());
        Ok(Some(self.labels.borrow().clone()))
    }
}

fn ask(labels: &impl Labels) -> crate::Result<Option<Response>> {
    let asked = relayed(&chat(new_chat())).unwrap();
    exchange(labels, &asked, ID, Duration::ZERO, Duration::ZERO)
}

#[test]
fn a_window_elsewhere_answers_and_the_labels_go() {
    let started = Response::Chat {
        reply: Reply::Started {
            agent: "claude".into(),
        },
    };
    let fake = Fake::new(|labels| {
        let asked = remote::Request::decode(&labels[&format!("{REQUEST_PREFIX}{ID}")]).unwrap();
        assert_eq!(
            asked.operation,
            WorkOp::Chat {
                chat: Box::new(new_chat())
            }
        );
        labels.insert(format!("{CLAIM_PREFIX}{ID}"), "1".into());
        labels.insert(
            format!("{REPLY_PREFIX}{ID}"),
            remote::encode_reply(&started).unwrap(),
        );
    });
    assert_eq!(ask(&fake).unwrap(), Some(started.clone()));
    assert!(fake.labels.borrow().is_empty());
}

#[test]
fn a_request_no_window_takes_is_withdrawn() {
    let fake = Fake::new(|_| {});
    assert_eq!(ask(&fake).unwrap(), None);
    assert!(fake.labels.borrow().is_empty());
    // Sent, withdrawn, cleared: never sent a second time.
    assert_eq!(fake.writes.get(), 3);
}

#[test]
fn a_request_dropped_after_it_was_sent_is_an_error_not_a_retry() {
    let fake = Fake::new(BTreeMap::clear);
    assert!(ask(&fake).is_err());
    assert_eq!(fake.writes.get(), 2);
}

#[test]
fn only_work_new_chats_and_the_signing_page_are_relayed() {
    assert!(relayed(&chat(new_chat())).is_some());
    assert!(relayed(&chat(ChatOp::Status)).is_none());
    let work = Request::Work(Call {
        caller: Caller::default(),
        op: WorkOp::Tabs {},
    });
    assert_eq!(relayed(&work).unwrap().operation, WorkOp::Tabs {});
    let signing = |op| {
        let caller = Caller::default();
        relayed(&Request::Signing(Call { caller, op })).map(|asked| asked.operation)
    };
    for op in [SigningOp::Create, SigningOp::Open] {
        assert_eq!(signing(op), Some(WorkOp::SigningOpen {}));
    }
    // It names the other computers.
    assert_eq!(signing(SigningOp::Status), None);
}

#[test]
fn only_an_answer_no_app_here_acted_on_is_asked_for_elsewhere() {
    let error = |code| Ok(Response::error(code, ""));
    assert!(unserved(&Err(crate::control::Error::Unavailable {
        path: "/tmp/none".into(),
        source: std::io::ErrorKind::ConnectionRefused.into(),
    })));
    assert!(unserved(&error(ErrorCode::WorkspaceNotFound)));
    assert!(!unserved(&error(ErrorCode::Timeout)));
    assert!(!unserved(&Err(crate::control::Error::NoResponse)));
    assert!(!unserved(&Ok(Response::done("ok"))));
}
