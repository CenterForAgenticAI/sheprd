use super::*;
use crate::{
    commit_keys::tests::install,
    control::protocol::{Request, Via},
    sidebar::layout_tests::fixture_window,
};
use gpui::{TestAppContext, VisualTestContext};

/// What `op` from `caller` is answered, once the app settles.
fn ask(cx: &mut VisualTestContext, op: SigningOp, caller: Caller) -> Response {
    let call = Call { caller, op };
    let (incoming, answer) = socket::Incoming::relayed(Request::Signing(call.clone()));
    let mut watches = Watches::default();
    cx.cx.update(|cx| serve(call, incoming, &mut watches, cx));
    cx.run_until_parked();
    cx.cx.update(|cx| watches.serve(cx));
    assert!(watches.is_empty());
    answer.poll().unwrap()
}

fn public(cx: &mut VisualTestContext) -> Option<String> {
    cx.cx.update(|cx| CommitKeys::public(cx))
}

#[gpui::test]
fn an_agent_makes_the_first_key_and_never_another(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let _carrier = install(cx, root.path());
    let (_view, cx) = cx.add_window_view(fixture_window);

    let outside = Caller {
        via: Some(Via::Mcp {
            client: None,
            session: None,
        }),
        ..Caller::default()
    };
    let refused = ask(cx, SigningOp::Create, outside);
    assert!(matches!(
        refused,
        Response::Error {
            code: ErrorCode::Unsupported,
            ..
        }
    ));
    assert_eq!(public(cx), None);

    let said = |response| match response {
        Response::Done { message } => message,
        other => panic!("{other:?}"),
    };
    let windows = cx.cx.update(|cx| cx.windows().len());
    let made = said(ask(cx, SigningOp::Create, Caller::default()));
    assert!(made.starts_with("Made"));
    assert!(made.contains("on this computer from now on sign"), "{made}");
    assert_eq!(cx.cx.update(|cx| CommitKeys::here(cx)), Some(State::Holds));
    let first = public(cx);
    assert!(first.is_some());
    let shown = cx.cx.update(|cx| cx.windows().len());
    assert_eq!(shown, windows + 1, "Settings shows the person the key");

    assert!(said(ask(cx, SigningOp::Create, Caller::default())).contains("none was made"));
    assert_eq!(public(cx), first);

    // One the person removed may be made again.
    cx.cx.update(CommitKeys::remove);
    cx.run_until_parked();
    assert!(said(ask(cx, SigningOp::Create, Caller::default())).starts_with("Made"));
    assert_ne!(public(cx), first);
}

/// A host's program has no say in a key that goes to every other computer.
#[gpui::test]
fn a_host_only_opens_the_page(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let _carrier = install(cx, root.path());
    let (view, cx) = cx.add_window_view(fixture_window);
    let windows = cx.cx.update(|cx| cx.windows().len());
    let answer = cx.update(|_, cx| view.update(cx, |_, cx| open_from_host(cx)));
    cx.run_until_parked();
    assert!(matches!(answer, Response::Done { message } if message.contains("No key was made")));
    assert_eq!(public(cx), None);
    assert_eq!(cx.cx.update(|cx| cx.windows().len()), windows + 1);
}
