#![allow(clippy::unwrap_used)]

use crate::app::{
    agent_log_setup::Place,
    shell::{AppView, Data, Page},
    theme,
};
use chrono::Local;
use gpui::{TestAppContext, VisualTestContext, WindowAppearance};
use sheprd_machine_broker_client::protocol::{
    AgentLog, LogEntry, LogLevel, LogNote, Owner, OwnerKind,
};
use sheprd_vm_menubar::{
    agent_log::Shown,
    clock::Clock,
    model::{BrokerSnapshot, MenuAction},
};
use std::sync::Arc;

fn open(cx: &mut TestAppContext, entries: Vec<LogEntry>) -> gpui::WindowHandle<AppView> {
    cx.update(|cx| {
        gpui_kit::init(cx);
        theme::apply(WindowAppearance::Light, cx);
    });
    cx.add_window(|_, cx| {
        let data = Data {
            snapshot: BrokerSnapshot {
                connected: true,
                ..BrokerSnapshot::default()
            },
            history: None,
            agent_log: Some(Arc::new(Shown {
                log: AgentLog {
                    entries,
                    ..AgentLog::default()
                },
                computers: Vec::new(),
            })),
            now_ms: 10_000,
        };
        let clock = Clock {
            zone: Local,
            twelve_hour: false,
        };
        let mut view = AppView::with_data(data, clock, cx);
        view.page = Page::AgentLog;
        view
    })
}

fn entry() -> LogEntry {
    LogEntry {
        id: 7,
        at_ms: 9_000,
        owner: Owner::new("codex", "Codex", OwnerKind::Agent).unwrap(),
        sent_from: None,
        note: LogNote {
            level: LogLevel::Destructive,
            message: "Reset the build".into(),
            command: Some("rm -rf target".into()),
            host: Some("db-01".into()),
            folder: None,
            task: None,
        },
        result: None,
        finished_ms: None,
    }
}

#[gpui::test]
fn every_state_of_the_page_draws(cx: &mut TestAppContext) {
    for entries in [Vec::new(), vec![entry()]] {
        let window = open(cx, entries);
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        for (by_task, selected) in [(false, Some(7)), (true, Some(7)), (true, Some(9))] {
            window
                .update(&mut cx, |view, _, cx| {
                    view.log.by_task = by_task;
                    view.log.selected = selected;
                    cx.notify();
                })
                .unwrap();
            cx.run_until_parked();
        }
    }
}

#[gpui::test]
fn setup_asks_for_a_host_only_for_another_computer(cx: &mut TestAppContext) {
    let window = open(cx, Vec::new());
    window
        .update(cx, |view, window, cx| {
            view.ask_log_setup(Place::ThisMac, window, cx);
            view.submit_sheet(window, cx);
            assert!(view.sheet.is_none());
            assert!(view.pending("log/").is_some());

            view.ask_log_setup(Place::Elsewhere, window, cx);
            view.submit_sheet(window, cx);
            assert!(view.sheet.is_some(), "it waits for a host");
            assert_eq!(
                view.log_setup_action(Place::Elsewhere, "me@db-01".into()),
                Some(MenuAction::ConnectLogComputer("me@db-01".into()))
            );
            assert_eq!(view.log_setup_action(Place::Elsewhere, "-oX".into()), None);
        })
        .unwrap();
}

#[gpui::test]
fn the_agents_page_and_its_key_sheet_draw(cx: &mut TestAppContext) {
    let window = open(cx, Vec::new());
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    window
        .update(&mut cx, |view, window, cx| {
            view.open(Page::Agents, cx);
            view.act(MenuAction::CopySetupPrompt, cx);
            assert!(view.pending("setup/").is_some());
            view.ask_connect(window, cx);
        })
        .unwrap();
    cx.run_until_parked();
}
