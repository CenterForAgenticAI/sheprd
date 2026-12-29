use super::*;
use crate::hub::{Workspace, layout_terminal};

const ONE: &str = "tmux-00000000-0000-4000-8000-000000000001";
const TWO: &str = "tmux-00000000-0000-4000-8000-000000000002";

fn id(raw: &str) -> TerminalId {
    TerminalId::new(raw).unwrap()
}

/// A tmux tab `tmux:tab:7` holding terminals ONE and TWO.
fn layout() -> Layout {
    let mut terminal = layout_terminal("tmux:tab:7", "Servers");
    terminal.panes[0].pane = format!("tmux:{ONE}");
    let mut second = terminal.panes[0].clone();
    second.pane = format!("tmux:{TWO}");
    terminal.panes.push(second);
    Layout {
        connected: true,
        boot: "tmux".into(),
        working: 0,
        waiting: 0,
        in_wsl: (0, 0),
        workspaces: vec![Workspace {
            id: "kept".into(),
            label: "Builds".into(),
            branch: None,
            cwd: "/repo".into(),
            worktree: None,
            session: None,
            chats: vec![],
            terminals: vec![terminal],
        }],
        ..Layout::default()
    }
}

#[test]
fn reads_follow_herdrs_parameters() {
    let layout = layout();
    let pane = format!("tmux:{ONE}");
    let read = |params: Value| request(ApiMethod::PaneRead, &params, &layout).unwrap();
    assert_eq!(
        read(
            json!({"pane_id": pane, "source": "visible", "format": "ansi", "scroll": 12, "since": 40})
        ),
        Request::Read {
            id: id(ONE),
            capture: Capture::Screen {
                up: 12,
                since: Some(40)
            },
            colors: true
        }
    );
    assert_eq!(
        read(json!({"pane_id": pane, "source": "visible", "format": "text"})),
        Request::Read {
            id: id(ONE),
            capture: Capture::Screen { up: 0, since: None },
            colors: false
        }
    );
    assert_eq!(
        read(json!({"pane_id": pane, "source": "recent", "lines": 50, "format": "ansi"})),
        Request::Read {
            id: id(ONE),
            capture: Capture::Recent { lines: 50 },
            colors: true
        }
    );
}

#[test]
fn only_a_listed_pane_or_tab_is_reached() {
    let layout = layout();
    let unlisted = "tmux:tmux-00000000-0000-4000-8000-000000000009";
    for method in [ApiMethod::PaneRead, ApiMethod::PaneClose] {
        assert!(matches!(
            request(method, &json!({"pane_id": unlisted}), &layout),
            Err(Error::UnknownChat)
        ));
    }
    assert!(matches!(
        request(
            ApiMethod::TabClose,
            &json!({"tab_id": "tmux:tab:8"}),
            &layout
        ),
        Err(Error::UnknownChat)
    ));
    assert_eq!(
        request(
            ApiMethod::TabClose,
            &json!({"tab_id": "tmux:tab:7"}),
            &layout
        )
        .unwrap(),
        Request::Close(vec![id(ONE), id(TWO)])
    );
    // The desktop keeps a tmux tab's layout.
    let split = json!({"target_pane_id": format!("tmux:{ONE}"), "direction": "right"});
    assert!(matches!(
        request(ApiMethod::PaneSplit, &split, &layout),
        Err(Error::TmuxAction)
    ));
}

#[test]
fn keys_and_text_go_to_their_pane() {
    let layout = layout();
    let pane = format!("tmux:{TWO}");
    assert_eq!(
        request(
            ApiMethod::PaneSendKeys,
            &json!({"pane_id": pane, "keys": ["ctrl+c", "enter", "a"]}),
            &layout
        )
        .unwrap(),
        Request::Keys {
            id: id(TWO),
            keys: vec!["C-c".into(), "Enter".into(), "a".into()]
        }
    );
    assert!(matches!(
        request(
            ApiMethod::PaneSendKeys,
            &json!({"pane_id": pane, "keys": ["hyper+x"]}),
            &layout
        ),
        Err(Error::Response)
    ));
    assert_eq!(
        request(
            ApiMethod::PaneSendText,
            &json!({"pane_id": pane, "text": "ls; pwd"}),
            &layout
        )
        .unwrap(),
        Request::Paste {
            id: id(TWO),
            text: "ls; pwd".into()
        }
    );
}

#[test]
fn herdr_key_names_map_to_tmux_names() {
    for (herdr, tmux) in [
        ("enter", "Enter"),
        ("esc", "Escape"),
        ("backspace", "BSpace"),
        ("ctrl+c", "C-c"),
        ("alt+b", "M-b"),
        ("ctrl+alt+left", "C-M-Left"),
        ("shift+tab", "BTab"),
        ("shift+up", "S-Up"),
        ("shift+a", "A"),
        ("f5", "F5"),
        ("shift+f12", "S-F12"),
        ("space", "Space"),
        ("slash", "/"),
        ("backtick", "`"),
        (";", ";"),
    ] {
        assert_eq!(tmux_key(herdr).as_deref(), Some(tmux), "{herdr}");
    }
    for bad in ["", "f13", "f0", "super+a", "home", "\u{7}"] {
        assert_eq!(tmux_key(bad), None, "{bad:?}");
    }
}
