//! Automations under +, the popover, and the strip that
//! follows a run the chat started. Nothing here starts a run: clicking Run
//! would ask this machine's `herdr-automate`, so the strip is drawn from a
//! run read to its end.

use super::{
    overlay::{attach_with, open, poll},
    *,
};
use crate::automations::{ChatRun, ChatScope, Machine, Read, Wanted, automate_pane, chat_fixtures};
use crate::{SheprdWindow, sidebar::ActivityPanel, teleport::Host};
use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext};
use sheprd_automation::report::{RunHook, Status as HostStatus};
use sheprd_client::ConnectTarget;
use std::sync::Arc;

fn snapshot() -> ServerMessage {
    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Idle;
    transcript.entries = vec![agent(1, "Ready.")];
    ServerMessage::Snapshot {
        cursor: cursor(1, 0),
        transcript: Box::new(transcript),
    }
}

/// This machine, as read with one chat automation on it.
fn offer(view: &Entity<SheprdWindow>, cx: &mut VisualTestContext) {
    install(view, chat_fixtures::status(), cx);
}

fn install(view: &Entity<SheprdWindow>, status: HostStatus, cx: &mut VisualTestContext) {
    view.update(cx, |view, _| {
        let Ok(host) = Host::new(&ConnectTarget::Local) else {
            panic!("this machine's host");
        };
        view.automations.install_for_test(
            Wanted {
                machine: Machine::Local,
                label: "This Mac".into(),
                endpoint: None,
                host,
            },
            Read::Ready(Arc::new(status)),
        );
    });
}

fn click(cx: &mut VisualTestContext, selector: &'static str) {
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("missing {selector}"));
    cx.simulate_click(bounds.center(), Modifiers::default());
}

fn pane_id(view: &Entity<SheprdWindow>, cx: &mut VisualTestContext) -> String {
    view.update(cx, |view, _| {
        view.chats
            .panes()
            .next()
            .map(|pane| pane.target.pane_id.clone())
            .unwrap_or_default()
    })
}

#[gpui::test]
fn plus_shows_automations_only_when_the_host_offers_an_automation(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach_with(&view, &program, snapshot(), cx);
    click(cx, "chat-attach");
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-automations").is_none());
    offer(&view, cx);
    poll(&view, &program, cx);
    let files = cx.debug_bounds("chat-attach-files").unwrap();
    let automations = cx.debug_bounds("chat-automations").unwrap();
    assert!(files.bottom() <= automations.top());
}

#[gpui::test]
fn the_popover_lists_the_automation_with_a_scope_switch(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach_with(&view, &program, snapshot(), cx);
    offer(&view, cx);
    poll(&view, &program, cx);
    click(cx, "chat-attach");
    poll(&view, &program, cx);
    click(cx, "chat-automations");
    poll(&view, &program, cx);
    let popover = cx.debug_bounds("chat-automations-popover").unwrap();
    let composer = cx.debug_bounds("chat-composer").unwrap();
    assert!(popover.bottom() <= composer.top());
    let row = cx.debug_bounds("chat-automation-0").unwrap();
    let run = cx.debug_bounds("chat-automation-run-0").unwrap();
    assert!(row.contains(&run.center()));
    assert!(cx.debug_bounds("chat-automation-1").is_none());
    assert!(cx.debug_bounds("chat-automations-open").is_some());
    let pane = pane_id(&view, cx);
    let scope = |view: &Entity<SheprdWindow>, cx: &mut VisualTestContext| {
        view.update(cx, |view, _| view.automations.chats.scope(&pane))
    };
    assert_eq!(scope(&view, cx), ChatScope::Pane);
    click(cx, "chat-automations-scope-all");
    poll(&view, &program, cx);
    assert_eq!(scope(&view, cx), ChatScope::All);
    // The switch keeps the popover open.
    assert!(cx.debug_bounds("chat-automations-popover").is_some());
    click(cx, "chat-attach");
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-automations-popover").is_none());
}

#[gpui::test]
fn the_strip_follows_the_chat_s_run_until_dismissed(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let _stream = attach_with(&view, &program, snapshot(), cx);
    offer(&view, cx);
    let pane = pane_id(&view, cx);
    view.update(cx, |view, _| {
        view.automations.chats.runs.insert(
            pane.clone(),
            ChatRun::read_for_test(Machine::Local, "pr-gate", chat_fixtures::prompted()),
        );
    });
    poll(&view, &program, cx);
    let strip = cx.debug_bounds("chat-automation-strip").unwrap();
    let composer = cx.debug_bounds("chat-composer").unwrap();
    assert!(strip.bottom() <= composer.top());
    for check in [
        "chat-automation-check-0",
        "chat-automation-check-1",
        "chat-automation-check-2",
    ] {
        assert!(strip.contains(&cx.debug_bounds(check).unwrap().center()));
    }
    assert!(cx.debug_bounds("chat-automation-check-3").is_none());
    // A finished run offers Dismiss rather than Stop.
    assert!(cx.debug_bounds("chat-automation-stop").is_none());
    click(cx, "chat-automation-dismiss");
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-automation-strip").is_none());
}

fn user(id: u64, text: &str) -> Entry {
    Entry {
        id: EntryId(id),
        kind: EntryKind::User {
            guest: None,
            files: 0,
            note: None,
            text: text.into(),
        },
    }
}

#[gpui::test]
fn a_chat_a_webhook_started_names_it_above_the_first_prompt(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Idle;
    transcript.entries = vec![user(1, "Fix CI."), agent(2, "Done.")];
    let snapshot = ServerMessage::Snapshot {
        cursor: cursor(1, 0),
        transcript: Box::new(transcript),
    };
    let _stream = attach_with(&view, &program, snapshot, cx);
    let started_for = |pane: String| {
        let mut status = chat_fixtures::status();
        let mut run = chat_fixtures::prompted().run;
        run.hook = Some(Box::new(RunHook {
            event: "workflow_run".into(),
            action: "failure".into(),
            branch: "main".into(),
            panes: vec![pane],
            ..RunHook::default()
        }));
        status.runs = vec![run];
        status
    };
    install(&view, started_for("another".into()), cx);
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-webhook").is_none());

    let pane = view.update(cx, |view, _| {
        automate_pane(&view.chats.panes().next().unwrap().target)
    });
    install(&view, started_for(pane), cx);
    poll(&view, &program, cx);
    click(cx, "chat-webhook");
    view.read_with(cx, |view, _| {
        assert!(view.automations.opened.is_some());
        assert_eq!(view.activity.panel, ActivityPanel::Automations);
    });
}

#[gpui::test]
fn a_chat_still_names_its_webhook_once_its_run_is_not_recent(cx: &mut TestAppContext) {
    let (view, _peer, cx) = open(cx, ConnectTarget::Local);
    let program = Program::new();
    let mut transcript = Transcript::new("Claude");
    transcript.status = Status::Idle;
    transcript.entries = vec![user(1, "Fix CI."), agent(2, "Done.")];
    let snapshot = ServerMessage::Snapshot {
        cursor: cursor(1, 0),
        transcript: Box::new(transcript),
    };
    let _stream = attach_with(&view, &program, snapshot, cx);
    let pane = view.update(cx, |view, _| {
        automate_pane(&view.chats.panes().next().unwrap().target)
    });
    let mut status = chat_fixtures::status();
    let mut run = chat_fixtures::prompted().run;
    run.id = 3;
    run.hook = Some(Box::new(RunHook {
        panes: vec![pane],
        ..RunHook::default()
    }));
    status.webhook_chats = vec![run];
    assert!(crate::automations::find_run(&status, 3).is_some());
    install(&view, status, cx);
    poll(&view, &program, cx);
    assert!(cx.debug_bounds("chat-webhook").is_some());
}
