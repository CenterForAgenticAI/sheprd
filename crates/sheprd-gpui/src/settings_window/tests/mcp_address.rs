//! Settings > MCP: asking where a client secret may go before it is sent.
use super::*;
use crate::settings_window::gateway::{PhoneSignIn, Place, Task};
use sheprd_mcp::{
    client::oauth::{ClientAuth, SecretAddress},
    gateway::{App as OauthApp, Auth, Record, Server, review::Stage},
};
use std::{sync::mpsc, time::Duration};

fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
}

fn record(auth: Auth) -> Record {
    Record::new(Server {
        name: "tickets".into(),
        url: Some("https://mcp.example.com/mcp".into()),
        auth,
        enabled: true,
        client_id: Some("my-app".into()),
        app: OauthApp {
            client_auth: ClientAuth::Basic,
            ..OauthApp::default()
        },
        ..Server::default()
    })
}

fn show(
    view: &Entity<SettingsWindow>,
    record: &Record,
    browser: Option<&str>,
    width: f32,
    cx: &mut VisualTestContext,
) {
    cx.simulate_resize(size(px(width), px(2000.)));
    view.update(cx, |view, cx| {
        view.section = Section::Mcp;
        view.init_gateway_fields(cx);
        let state = &mut view.gateway;
        state.settings.servers = vec![record.clone()];
        state.needs_address.insert(record.id);
        state.place = Place::Row(record.id);
        state.address = Some((
            record.clone(),
            SecretAddress {
                token_endpoint: format!("https://login.example.org/{}", "tenant".repeat(40)),
                authorization_endpoint: browser.map(Into::into),
            },
        ));
        cx.notify();
    });
    draw(cx);
}

#[gpui::test]
fn signing_in_or_testing_asks_first(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(skill_fixture);
    let record = record(Auth::Oauth);
    view.update(cx, |view, _| {
        let state = &mut view.gateway;
        for task in [Task::Login(record.clone()), Task::Probe(record.clone())] {
            assert!(!matches!(state.ask_first(task), Task::Address(_)));
        }
        state.needs_address.insert(record.id);
        for task in [Task::Login(record.clone()), Task::Probe(record.clone())] {
            assert!(matches!(state.ask_first(task), Task::Address(r) if r == record));
        }
        // Another computer signs in, so nothing is sent from here.
        let mut elsewhere = record.clone();
        elsewhere.shared = true;
        elsewhere.home = "other".into();
        assert!(matches!(
            state.ask_first(Task::Probe(elsewhere)),
            Task::Probe(_)
        ));
    });
}

#[gpui::test]
fn the_question_fits_its_row_and_its_page_and_can_be_declined(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(skill_fixture);
    for auth in [Auth::Oauth, Auth::ClientCredentials] {
        let record = record(auth);
        let sign_in: &'static str = format!("mcp-sign-in-{}", record.id).leak();
        for (width, page) in [(960., false), (640., false), (640., true)] {
            view.update(cx, |view, _| {
                view.gateway.open = page.then_some(record.id);
            });
            show(&view, &record, None, width, cx);
            let panel = cx.debug_bounds("mcp-address").unwrap();
            assert!(panel.right() <= px(width));
            for id in ["mcp-address-url", "mcp-address-send", "mcp-address-cancel"] {
                let bounds = cx.debug_bounds(id).unwrap();
                assert!(
                    bounds.left() >= panel.left() && bounds.right() <= panel.right(),
                    "{id}"
                );
                assert!(bounds.bottom() <= panel.bottom(), "{id}");
            }
            assert!(cx.debug_bounds("mcp-address-browser").is_none());
            assert!(cx.debug_bounds(sign_in).is_none(), "one way to go on");
        }
        let cancel = cx.debug_bounds("mcp-address-cancel").unwrap();
        cx.simulate_click(cancel.center(), Default::default());
        draw(cx);
        assert!(cx.debug_bounds("mcp-address").is_none());
        // Declining leaves a way back to the question.
        assert!(cx.debug_bounds(sign_in).is_some());
        view.read_with(cx, |view, _| assert!(!view.gateway.busy));
    }
}

#[gpui::test]
fn a_browser_on_another_host_is_pointed_out(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(skill_fixture);
    let record = record(Auth::Oauth);
    show(
        &view,
        &record,
        Some("https://login.example.org/auth"),
        960.,
        cx,
    );
    assert!(cx.debug_bounds("mcp-address-browser").is_none());
    show(
        &view,
        &record,
        Some("https://accounts.example.com/auth"),
        960.,
        cx,
    );
    assert!(cx.debug_bounds("mcp-address-browser").is_some());
    // An edited server needs a new answer.
    view.update(cx, |view, cx| {
        view.gateway.settings.servers[0].server.url = Some("https://other.example/mcp".into());
        cx.notify();
    });
    draw(cx);
    assert!(cx.debug_bounds("mcp-address").is_none());
}

#[gpui::test]
fn a_phone_waits_for_the_answer_and_hears_when_there_is_none(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(skill_fixture);
    let asked = record(Auth::Oauth);
    let (send, heard) = mpsc::channel();
    let phone = PhoneSignIn::with(asked.id, move |stage| {
        let _ = send.send(stage);
    });
    for step in [
        Task::Login(asked.clone()),
        Task::Address(asked.clone()),
        Task::Confirm(asked.clone(), "https://login.example.org/token".into()),
    ] {
        assert!(phone.goes_on(&step));
    }
    for other in [Task::Load, Task::Login(record(Auth::Oauth))] {
        assert!(!phone.goes_on(&other));
    }
    show(&view, &asked, None, 960., cx);
    view.update(cx, |view, _| view.gateway.phone_sign_in = Some(phone));
    assert!(heard.try_recv().is_err(), "the question is still open");
    let cancel = cx.debug_bounds("mcp-address-cancel").unwrap();
    cx.simulate_click(cancel.center(), Default::default());
    let stage = heard.recv_timeout(Duration::from_secs(10)).unwrap();
    assert!(stage == Stage::Failed);
    // Only once.
    assert!(heard.recv_timeout(Duration::from_secs(10)).is_err());
}
