use super::super::stop::tests::{daemon, dialog, open, open_another, summary};
use super::*;
use core::prelude::v1::test;
use gpui::TestAppContext;
use sheprd_remote_control::control::sharing::ShareLink;

fn created(share: u128) -> ShareCreated {
    let mut summary = summary("w1:p1");
    summary.share = Uuid::from_u128(share);
    ShareCreated {
        share: summary,
        grant: Uuid::nil(),
        link: ShareLink::new("https://relay.example.test/share/#secret".into()),
    }
}

#[gpui::test]
fn a_list_read_before_a_share_was_made_does_not_hide_it(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, daemon, None);
    let other = open_another(&view, cx);
    cx.run_until_parked();
    let since = cx.update(|_, cx| count(cx));
    view.update(cx, |view, cx| {
        let dialog = view.menu.remote_share.as_mut().unwrap();
        dialog.show_created(created(8), ShareOwner::Delegated, ShareCard::None, cx);
    });
    cx.run_until_parked();
    // The other window's open popover has it at once.
    assert_eq!(dialog(&other, cx, |it| it.active.len()), 2);
    for (since, listed) in [(since, true), (since + 1, false)] {
        other.update(cx, |view, cx| {
            let dialog = view.menu.remote_share.as_mut().unwrap();
            // The host's answer has only the older share.
            dialog.active.retain(|it| it.share == Uuid::from_u128(7));
            dialog.active_owners.remove(&Uuid::from_u128(8));
            dialog.note_listed(ShareOwner::Delegated, since, cx);
            assert_eq!(dialog.active.len(), if listed { 2 } else { 1 });
        });
        cx.update(|_, cx| {
            Supervisor::share_stopped(cx, "w1:p1", Uuid::from_u128(7));
            assert_eq!(Supervisor::is_pane_shared("w1:p1", cx), listed);
        });
    }
}
