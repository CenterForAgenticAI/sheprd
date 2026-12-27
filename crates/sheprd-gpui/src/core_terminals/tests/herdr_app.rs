//! The Herdr desktop app's spaces: joining local and remote cores before
//! any Herdr 2 tab opens, showing the read-only flash over core terminal
//! tabs, and marking read-only spaces in the sidebar.

use crate::{
    SheprdWindow,
    browser::{HerdrSpace, HerdrSpaces, HerdrTab, Scope, Store, herdr_app_id},
    config::LayoutMode,
    controls::Command,
    core_terminals::{Error, Host, Hub, Start, panes::Panes},
    endpoint::Endpoint,
    i18n::fl,
    sidebar::layout_tests::{SidebarFixture, fixture_window},
};
use gpui::{Context, Entity, TestAppContext, VisualTestContext, prelude::*, px, size};
use sheprd_backend::TerminalId;
use sheprd_client::ConnectTarget;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicUsize, Ordering},
};

static ASKED: Mutex<Vec<Start>> = Mutex::new(Vec::new());

fn window(cx: &mut TestAppContext) -> (Entity<SheprdWindow>, &mut VisualTestContext) {
    let (fixture, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| fixture_window(window, cx));
        SidebarFixture(view)
    });
    let view = cx.update(|_, cx| fixture.read(cx).0.clone());
    (view, cx)
}

fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        window.refresh();
        let _ = cx.update_window(window.window_handle(), |_, window, cx| {
            let _ = window.draw(cx);
        });
    });
}

fn ssh() -> ConnectTarget {
    ConnectTarget::Ssh {
        target: "fixture".into(),
        session: "default".into(),
    }
}

fn remote_scope() -> Scope {
    Scope::endpoint("ssh:fixture")
}

fn mirror_storefront(view: &mut SheprdWindow, cx: &mut Context<SheprdWindow>) {
    let scope = crate::browser::scope(&view.endpoints[0]);
    let terminal = TerminalId::new("t1").unwrap();
    let spaces = HerdrSpaces {
        spaces: vec![HerdrSpace {
            id: herdr_app_id("web"),
            label: "Storefront".into(),
            custom: true,
            cwd: "/src/web".into(),
            tabs: vec![HerdrTab {
                id: herdr_app_id("dev"),
                name: Some("dev".into()),
                panes: Panes::single(terminal),
            }],
        }],
        listed: [herdr_app_id("web"), herdr_app_id("dev")].into(),
    };
    Store::update(cx, |store| store.mirror_herdr_app(&scope, &spaces));
    view.refresh_core_session(cx);
}

#[gpui::test]
fn reading_herdrs_spaces_joins_this_computers_core_without_starting_it(cx: &mut TestAppContext) {
    let (view, cx) = window(cx);
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.core_terminals.hub = Hub::with_join(|start| {
                if let Ok(mut asked) = ASKED.lock() {
                    asked.push(start);
                }
                Err(Error::NotBundled)
            });
            view.sync_herdr_app(cx);
        })
    });
    assert_eq!(
        view.read_with(cx, |view, _| view.core_terminals.hub.dials()),
        1
    );
    // The attempt runs on a thread of its own.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while ASKED.lock().unwrap().is_empty() && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(*ASKED.lock().unwrap(), [Start::Join]);
}

#[gpui::test]
fn selecting_a_remote_host_joins_its_core_until_known_missing(cx: &mut TestAppContext) {
    let (view, cx) = window(cx);
    let dials = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&dials);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.core_terminals.hub = Hub::with_join(|_| Err(Error::NotBundled));
            let remote = Endpoint::new("ssh:fixture".into(), "fixture".into(), ssh(), true);
            view.endpoints.push(remote);
            view.selected_endpoint = 1;
            view.core_terminals.set_remote_hub_for_test(
                remote_scope(),
                ssh(),
                Hub::with_join(move |_| {
                    count.fetch_add(1, Ordering::SeqCst);
                    Err(Error::Bridge(
                        sheprd_client::core_bridge::Error::Missing.into(),
                    ))
                }),
            );
            view.sync_herdr_app(cx);
            // Local core is untouched while a remote host is selected.
            assert_eq!(view.core_terminals.hub.dials(), 0);
            let host = Host::Remote(remote_scope());
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while !view.core_terminals.lacks_core(&host) {
                assert!(std::time::Instant::now() < deadline);
                view.poll_core_terminals(window, cx);
                std::thread::yield_now();
            }
            // Once known to lack herdr-core, further ticks stop dialing it.
            let before = dials.load(Ordering::SeqCst);
            view.sync_herdr_app(cx);
            assert_eq!(dials.load(Ordering::SeqCst), before);
            assert_eq!(before, 1);
        });
    });
}

#[gpui::test]
fn paused_or_detached_remote_host_is_not_dialed_for_herdrs_spaces(cx: &mut TestAppContext) {
    let (view, cx) = window(cx);
    let dials = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&dials);
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.endpoints.push(Endpoint::new(
                "ssh:fixture".into(),
                "fixture".into(),
                ssh(),
                false,
            ));
            view.selected_endpoint = 1;
            view.core_terminals.set_remote_hub_for_test(
                remote_scope(),
                ssh(),
                Hub::with_join(move |_| {
                    count.fetch_add(1, Ordering::SeqCst);
                    Err(Error::NotBundled)
                }),
            );
            view.sync_herdr_app(cx);
            assert_eq!(dials.load(Ordering::SeqCst), 0);

            view.endpoints[1].enabled = true;
            view.detach_endpoint(cx);
            view.sync_herdr_app(cx);
            assert_eq!(dials.load(Ordering::SeqCst), 0);
        });
    });
}

#[gpui::test]
fn new_tab_in_herdrs_space_draws_the_read_only_flash_over_core_tabs(cx: &mut TestAppContext) {
    let (view, cx) = window(cx);
    cx.simulate_resize(size(px(1000.), px(640.)));
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            mirror_storefront(view, cx);
            assert!(view.focus_kept_workspace(&herdr_app_id("web"), cx));
            let scope = crate::browser::scope(&view.endpoints[0]);
            let tab = cx
                .global::<Store>()
                .in_workspace(&scope, &herdr_app_id("web"))
                .next()
                .expect("Herdr's tab")
                .id;
            view.show_browser_tab(tab, window, cx);
            view.command(Command::Tab, window, cx);
            let (flash, _) = view.flash.as_ref().expect("refusal flash set immediately");
            assert_eq!(flash.text, fl!("core-terminals-herdr-app-read-only"));
        });
    });
    draw(cx);
    assert!(
        cx.debug_bounds("flash").is_some(),
        "flash must paint over core terminal tabs"
    );
}

#[gpui::test]
fn herdrs_spaces_show_a_read_only_badge_in_every_sidebar_layout(cx: &mut TestAppContext) {
    let (view, cx) = window(cx);
    cx.simulate_resize(size(px(1000.), px(640.)));
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            mirror_storefront(view, cx);
        });
    });
    for mode in [
        LayoutMode::default(),
        LayoutMode::Orca,
        LayoutMode::Superset,
        LayoutMode::Minimal,
    ] {
        cx.update(|_, cx| {
            view.update(cx, |view, cx| {
                view.config.layout.mode = mode;
                cx.notify();
            });
        });
        draw(cx);
        assert!(
            cx.debug_bounds("read-only-Storefront").is_some(),
            "missing read-only badge in {mode:?}"
        );
    }
}
