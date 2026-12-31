use super::*;
use crate::{
    SheprdWindow,
    browser::{Location, Store},
    chat::{
        Route, Surface, Target, core_pane, link::Link, window::space_title::first_prompt_label,
    },
    core_terminals::panes::Panes,
    sidebar::layout_tests::{SidebarFixture, fixture_window},
};
use gpui::{Entity, TestAppContext, VisualTestContext, prelude::*};
use sheprd_backend::TerminalId;
use sheprd_chat_protocol::{EndpointId, Entry, EntryId, EntryKind, Transcript};
use sheprd_vcs::git::Identity;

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

fn user_entry(id: u64, text: &str) -> Entry {
    Entry {
        id: EntryId(id),
        kind: EntryKind::User {
            text: text.to_owned(),
            files: 0,
            note: None,
            guest: None,
        },
    }
}

fn checkout(root: &str, branch: &str, linked: bool) -> Identity {
    Identity {
        branch: Some(branch.to_owned()),
        key: "/repo/.git".to_owned(),
        label: "repo".to_owned(),
        linked,
        root: root.to_owned(),
    }
}

/// Attaches a stand-in chat for `terminal` carrying `entries` into `view.chats`.
fn attach_chat(
    view: &Entity<SheprdWindow>,
    cx: &mut VisualTestContext,
    terminal: &TerminalId,
    entries: Vec<Entry>,
) -> Program {
    let program = Program::new();
    let path = program.path.clone();
    let key = core_pane::key(terminal);
    let target = Target {
        endpoint: EndpointId::random(),
        existing: None,
        pane_id: key.clone(),
        route: Route::Local,
        surface: Surface::Core(terminal.clone()),
    };
    let now = Instant::now();
    cx.update(|_, cx| {
        view.update(cx, |view, _| {
            view.chats
                .reconcile(vec![target], now, &mut |_, since, resend| {
                    Link::start(path.clone(), since, resend)
                });
        });
    });
    let (mut stream, _) = program.accept();
    send(&mut stream, &welcome());
    send(&mut stream, &snapshot(cursor(1, 0), entries));
    wait_until(|| {
        cx.update(|_, cx| {
            view.update(cx, |view, _| {
                view.chats.poll(now, |_| true);
                view.chats.pane(&key).is_some_and(|pane| pane.available())
            })
        })
    });
    program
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
    transcript.entries.push(user_entry(2, "second prompt"));
    assert_eq!(
        first_prompt_label(&transcript).as_deref(),
        Some("rename spaces on first prompt")
    );
}

#[test]
fn a_prompt_of_files_alone_leaves_the_name_to_the_next() {
    let mut transcript = Transcript::new("Claude");
    transcript.entries.push(Entry {
        id: EntryId(1),
        kind: EntryKind::User {
            text: format!("[a.png]\n{}a.png", sheprd_chat_protocol::ATTACHED),
            files: 1,
            note: None,
            guest: None,
        },
    });
    assert_eq!(first_prompt_label(&transcript), None);
    transcript.entries.push(user_entry(2, "fix the tabs"));
    assert_eq!(
        first_prompt_label(&transcript).as_deref(),
        Some("fix the tabs")
    );
}

#[gpui::test]
fn generated_linked_worktree_uses_first_prompt_from_attached_transcript(cx: &mut TestAppContext) {
    let (view, cx) = window(cx);
    let terminal = tmux_id("000000000010");
    let cwd = "/repo/worktree-green-meadow-54ab";
    let scope = cx.update(|_, cx| {
        let endpoint = &view.read(cx).endpoints[0];
        crate::browser::scope(endpoint)
    });
    let ws_id = cx.update(|_, cx| {
        Store::update(cx, |store| {
            let id = store
                .keep_workspace(&scope, "worktree-green-meadow-54ab", cwd, false)
                .unwrap();
            store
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
            id
        })
    });

    // Attach a transcript that already has two prompts (e.g. sent while desktop
    // was closed): the space must take the FIRST prompt, not the latest.
    let _program = attach_chat(
        &view,
        cx,
        &terminal,
        vec![
            user_entry(1, "fix space titles"),
            user_entry(2, "commit and push"),
        ],
    );

    // Before Git confirms this is a linked worktree, do not rename.
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            assert!(!view.name_generated_core_spaces(cx));
        });
    });

    // Once Git confirms a linked worktree, the first prompt names the space.
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.core_terminals
                .seed_checkout(cwd, Some(checkout(cwd, "worktree/green-meadow-54ab", true)));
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
    assert!(ws.named.custom());

    // A subsequent poll never renames it again.
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            assert!(!view.name_generated_core_spaces(cx));
        });
    });
}

#[gpui::test]
fn main_checkout_with_generated_looking_folder_is_never_renamed(cx: &mut TestAppContext) {
    let (view, cx) = window(cx);
    let terminal = tmux_id("000000000011");
    let cwd = "/code/fix-bug-cafe";
    let scope = cx.update(|_, cx| {
        let endpoint = &view.read(cx).endpoints[0];
        crate::browser::scope(endpoint)
    });
    let ws_id = cx.update(|_, cx| {
        Store::update(cx, |store| {
            let id = store
                .keep_workspace(&scope, "fix-bug-cafe", cwd, false)
                .unwrap();
            store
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
            id
        })
    });

    let _program = attach_chat(
        &view,
        cx,
        &terminal,
        vec![user_entry(1, "fix space titles")],
    );

    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.core_terminals
                .seed_checkout(cwd, Some(checkout(cwd, "main", false)));
            assert!(!view.name_generated_core_spaces(cx));
        });
    });
    let ws = cx.update(|_, cx| {
        cx.global::<Store>()
            .kept_workspace(&scope, &ws_id)
            .unwrap()
            .clone()
    });
    assert_eq!(ws.label, "fix-bug-cafe");
    assert!(!ws.named.custom());
}
