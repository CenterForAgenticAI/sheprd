use super::*;
use crate::{
    browser::{Location, Store},
    core_terminals::panes::Panes,
    sidebar::layout_tests::{SidebarFixture, fixture_window},
};
use gpui::{Entity, TestAppContext, VisualTestContext, prelude::*};
use sheprd_backend::{AgentStatus, RunState, TerminalId, TerminalInfo};
use sheprd_chat_protocol::{EndpointId, Entry, EntryId, TOKEN};
use std::collections::BTreeMap;

fn window(cx: &mut TestAppContext) -> (Entity<SheprdWindow>, &mut VisualTestContext) {
    let (fixture, cx) = cx.add_window_view(|window, cx| {
        let view = cx.new(|cx| fixture_window(window, cx));
        SidebarFixture(view)
    });
    let view = cx.update(|_, cx| fixture.read(cx).0.clone());
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.live.snapshot = None;
            view.live.missing_installation = true;
            view.refresh_core_session(cx);
        });
    });
    (view, cx)
}

fn tmux_id(suffix: &str) -> TerminalId {
    TerminalId::new(format!("tmux-00000000-0000-4000-8000-{suffix}")).unwrap()
}

#[test]
fn first_prompt_label_strips_attachments_and_uses_first_prompt() {
    let mut transcript = Transcript::new("Antigravity");
    assert_eq!(first_prompt_label(&transcript), None);
    transcript.entries.push(Entry {
        id: EntryId(1),
        kind: EntryKind::User {
            text: format!(
                "rename spaces on first prompt\n{}notes.md",
                sheprd_chat_protocol::ATTACHED
            ),
            files: 1,
            note: None,
            guest: None,
        },
    });
    transcript.entries.push(Entry {
        id: EntryId(2),
        kind: EntryKind::User {
            text: "second prompt".to_owned(),
            files: 0,
            note: None,
            guest: None,
        },
    });
    assert_eq!(
        first_prompt_label(&transcript).as_deref(),
        Some("rename spaces on first prompt")
    );
}

#[gpui::test]
fn generated_kept_space_is_renamed_once_from_tmux_chat_prompt(cx: &mut TestAppContext) {
    let (view, cx) = window(cx);
    let terminal = tmux_id("000000000010");
    let scope = cx.update(|_, cx| {
        let endpoint = &view.read(cx).endpoints[0];
        crate::browser::scope(endpoint)
    });
    let (ws_id, tab) = cx.update(|_, cx| {
        Store::update(cx, |store| {
            let id = store
                .keep_workspace(
                    &scope,
                    "worktree-green-meadow-54ab",
                    "/repo/worktree-green-meadow-54ab",
                    false,
                )
                .unwrap();
            let tab = store
                .open(
                    scope.clone(),
                    &id,
                    Some(Location::core_terminal(
                        Panes::single(terminal.clone()),
                        false,
                    )),
                    None,
                )
                .unwrap();
            (id, tab)
        })
    });

    let endpoint = EndpointId::random().to_string();
    let make_info = |title: Option<&str>| TerminalInfo {
        agent: AgentStatus::Idle,
        cwd: None,
        foreground: Some(sheprd_backend::Process {
            pid: 42,
            name: "sheprd-acp".to_owned(),
            argv: Vec::new(),
        }),
        id: terminal.clone(),
        labels: BTreeMap::from([(TOKEN.to_owned(), endpoint.clone())]),
        name: None,
        reporter: Some("Antigravity".to_owned()),
        state: RunState::Running,
        title: title.map(str::to_owned),
    };

    // Before any prompt, the generated worktree name stays.
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.core_terminals
                .set_tmux_available_for_test(&Host::Local, true);
            view.core_terminals.show_for_test(
                tab,
                Panes::single(terminal.clone()),
                false,
                vec![make_info(None)],
            );
            assert!(!view.name_generated_core_spaces(cx));
        });
    });
    let label = cx.update(|_, cx| {
        cx.global::<Store>()
            .kept_workspace(&scope, &ws_id)
            .unwrap()
            .label
            .clone()
    });
    assert_eq!(label, "worktree-green-meadow-54ab");

    // On the first prompt, the generated space is renamed and marked custom.
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.core_terminals.show_for_test(
                tab,
                Panes::single(terminal.clone()),
                false,
                vec![make_info(Some("fix space titles"))],
            );
            assert!(view.name_generated_core_spaces(cx));
        });
    });
    let ws = cx.update(|_, cx| {
        cx.global::<Store>()
            .kept_workspace(&scope, &ws_id)
            .unwrap()
            .clone()
    });
    assert_eq!(ws.label, "fix space titles");
    assert!(ws.custom);

    // A second prompt does not overwrite the space name.
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.core_terminals.show_for_test(
                tab,
                Panes::single(terminal.clone()),
                false,
                vec![make_info(Some("commit and push"))],
            );
            assert!(!view.name_generated_core_spaces(cx));
        });
    });
    let label = cx.update(|_, cx| {
        cx.global::<Store>()
            .kept_workspace(&scope, &ws_id)
            .unwrap()
            .label
            .clone()
    });
    assert_eq!(label, "fix space titles");
}

#[gpui::test]
fn non_generated_kept_space_is_never_renamed(cx: &mut TestAppContext) {
    let (view, cx) = window(cx);
    let terminal = tmux_id("000000000011");
    let scope = cx.update(|_, cx| {
        let endpoint = &view.read(cx).endpoints[0];
        crate::browser::scope(endpoint)
    });
    let (ws_id, tab) = cx.update(|_, cx| {
        Store::update(cx, |store| {
            let id = store
                .keep_workspace(&scope, "herdr-gpui", "/code/herdr-gpui", false)
                .unwrap();
            let tab = store
                .open(
                    scope.clone(),
                    &id,
                    Some(Location::core_terminal(
                        Panes::single(terminal.clone()),
                        false,
                    )),
                    None,
                )
                .unwrap();
            (id, tab)
        })
    });

    let endpoint = EndpointId::random().to_string();
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.core_terminals
                .set_tmux_available_for_test(&Host::Local, true);
            view.core_terminals.show_for_test(
                tab,
                Panes::single(terminal.clone()),
                false,
                vec![TerminalInfo {
                    agent: AgentStatus::Idle,
                    cwd: None,
                    foreground: Some(sheprd_backend::Process {
                        pid: 42,
                        name: "sheprd-acp".to_owned(),
                        argv: Vec::new(),
                    }),
                    id: terminal.clone(),
                    labels: BTreeMap::from([(TOKEN.to_owned(), endpoint)]),
                    name: None,
                    reporter: Some("Antigravity".to_owned()),
                    state: RunState::Running,
                    title: Some("fix space titles".to_owned()),
                }],
            );
            assert!(!view.name_generated_core_spaces(cx));
        });
    });
    let label = cx.update(|_, cx| {
        cx.global::<Store>()
            .kept_workspace(&scope, &ws_id)
            .unwrap()
            .label
            .clone()
    });
    assert_eq!(label, "herdr-gpui");
}
