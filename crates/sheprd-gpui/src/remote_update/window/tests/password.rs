//! The password prompt an update started here opens when the machine waits.
use super::*;
use crate::remote_update::{Phase, Remote};

fn waiting(phase: Phase) -> Remote {
    Remote {
        phase,
        latest: Some("20261109.2".into()),
        current: Some("20261101.1".into()),
        detail: None,
    }
}

#[gpui::test]
fn the_prompt_opens_once_and_closing_it_wipes_the_password(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(fixture_window);
    view.update_in(cx, |view, window, cx| {
        let start = Instant::now();
        let machine = seed(view, start);
        let host = view.remote_updates.host_mut(&machine).unwrap();
        host.install = Some(Install::new(Some("20261101.1".into()), start));
        host.take(Ok(waiting(Phase::Authorizing)), start);
        host.last = Some(Instant::now());

        view.poll_remote_updates(window, cx);
        assert_eq!(view.menu.page, Some(Page::RemoteUpdate));
        assert!(matches!(
            view.remote_updates.dialog,
            Some(Dialog::Password(ref asked)) if *asked == machine
        ));
        assert!(view.remote_password_focused(window, cx));
        let input = view.remote_updates.password.as_ref().unwrap().input.clone();
        input.update(cx, |input, cx| input.set_text_quiet("typed", cx));

        view.dismiss_menu(window, cx);
        assert!(view.remote_updates.password.is_none());
        assert!(view.remote_updates.dialog.is_none());
        assert_eq!(input.read(cx).text(), "", "the field is wiped");

        // Closed without an answer: the pill stays, the window asks no more.
        view.poll_remote_updates(window, cx);
        assert_eq!(view.menu.page, None);
        assert!(matches!(
            view.remote_updates.host(&machine).unwrap().pill(),
            Some(Pill::Password { rejected: false })
        ));
        // The pill opens it again.
        assert!(view.ask_remote_update(&machine, window, cx));
        assert!(matches!(
            view.remote_updates.dialog,
            Some(Dialog::Password(_))
        ));
    });
}

#[gpui::test]
fn sending_closes_the_prompt_and_waits_before_asking_again(cx: &mut gpui::TestAppContext) {
    let (view, cx) = cx.add_window_view(fixture_window);
    view.update_in(cx, |view, window, cx| {
        let start = Instant::now();
        let machine = seed(view, start);
        let host = view.remote_updates.host_mut(&machine).unwrap();
        host.install = Some(Install::new(Some("20261101.1".into()), start));
        host.take(Ok(waiting(Phase::Rejected)), start + INSTALL_LIMIT);
        host.last = Some(Instant::now());
        view.poll_remote_updates(window, cx);
        // The local deadline passed, but the machine still wants a password.
        assert!(view.remote_updates.password.is_none());
        assert!(view.ask_remote_update(&machine, window, cx));
        let input = view.remote_updates.password.as_ref().unwrap().input.clone();
        input.update(cx, |input, cx| input.set_text_quiet("wrong", cx));
        // Nothing typed sends nothing; something typed is sent and wiped.
        let sent = Instant::now();
        view.send_remote_password(window, cx);
        assert!(view.remote_updates.password.is_none());
        assert_eq!(input.read(cx).text(), "");
        assert_eq!(view.menu.page, None);
        let install = view
            .remote_updates
            .host(&machine)
            .unwrap()
            .install
            .as_ref()
            .unwrap();
        assert!(!install.asked);
        assert!(install.failed.is_none());
        assert!(install.started >= sent);
        assert!(install.quiet_until.is_some());
        // The machine still reports the earlier rejection: not asked yet.
        view.poll_remote_updates(window, cx);
        assert_eq!(view.menu.page, None);
    });
}
