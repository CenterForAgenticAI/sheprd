use super::*;
use crate::hub::Layout;
use serde_json::{Value, json};
use sheprd_backend::{
    History, HistoryAnswer, RunState, Size, SurfaceUpdate, Terminal, TerminalInfo,
};
use std::sync::Mutex;

const LEFT: &str = "tmux-00000000-0000-4000-8000-000000000001";
const NEW: &str = "tmux-00000000-0000-4000-8000-000000000009";

fn id(id: &str) -> TerminalId {
    TerminalId::new(id).unwrap()
}

/// tmux as a test drives it: lists `LEFT` in `/repo`, starts `NEW`, and
/// remembers what it was asked.
#[derive(Default)]
struct Fake {
    spawned: Mutex<Vec<Spawn>>,
    killed: Mutex<Vec<TerminalId>>,
}

enum Never {}

impl Terminal for Never {
    type Error = sheprd_tmux::Error;
    fn input(
        &mut self,
        _: &sheprd_client::protocol::ClientPaneInputEvent,
    ) -> std::result::Result<(), Self::Error> {
        match *self {}
    }
    fn resize(&mut self, _: Size) -> std::result::Result<(), Self::Error> {
        match *self {}
    }
    fn focus(&mut self, _: bool) -> std::result::Result<(), Self::Error> {
        match *self {}
    }
    fn cell_pixels(&mut self, _: u16, _: u16) -> std::result::Result<(), Self::Error> {
        match *self {}
    }
    fn next(
        &mut self,
        _: std::time::Duration,
    ) -> std::result::Result<Vec<SurfaceUpdate>, Self::Error> {
        match *self {}
    }
    fn history(&mut self, _: &History) -> std::result::Result<HistoryAnswer, Self::Error> {
        match *self {}
    }
}

impl Backend for Fake {
    type Error = sheprd_tmux::Error;
    type Terminal = Never;

    fn terminals(&self) -> std::result::Result<Vec<TerminalInfo>, Self::Error> {
        Ok(vec![info(LEFT)])
    }

    fn attach(
        &self,
        _: &TerminalId,
        _: Size,
        _: sheprd_backend::Role,
    ) -> std::result::Result<Never, Self::Error> {
        Err(sheprd_tmux::Error::NameTaken)
    }

    fn spawn(&self, spawn: &Spawn) -> std::result::Result<TerminalInfo, Self::Error> {
        self.spawned.lock().unwrap().push(spawn.clone());
        Ok(info(NEW))
    }

    fn kill(&self, terminal: &TerminalId) -> std::result::Result<(), Self::Error> {
        self.killed.lock().unwrap().push(terminal.clone());
        Ok(())
    }
}

fn info(terminal: &str) -> TerminalInfo {
    TerminalInfo {
        agent: sheprd_backend::AgentStatus::Unknown,
        cwd: Some("/repo".into()),
        foreground: None,
        id: id(terminal),
        labels: BTreeMap::new(),
        name: None,
        reporter: None,
        state: RunState::Running,
        title: None,
    }
}

/// Saved tabs holding tab 7 of `LEFT` alone, in workspace `kept`.
fn saved(dir: &Path, panes: Value) -> std::path::PathBuf {
    let path = dir.join("browser-tabs.json");
    let file = json!({
        "workspaces": [{"id": "kept", "scope": "s", "label": "Builds", "cwd": "/repo"}],
        "tabs": [{"id": 7, "scope": "s", "workspace_id": "kept", "title": "Shell",
            "location": {"kind": "core_terminal", "panes": panes}}],
    });
    std::fs::write(&path, serde_json::to_vec(&file).unwrap()).unwrap();
    path
}

fn place(path: &Path) -> Place<'_> {
    Place {
        path,
        scope: "s",
        session: None,
        tab: 7,
    }
}

fn location(path: &Path) -> Value {
    let file: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    file["tabs"][0]["location"].clone()
}

#[test]
fn tab_ids_name_the_saved_tab_on_their_session() {
    assert_eq!(tab_ref("tmux:tab:7"), Some(TabRef::File(7)));
    assert_eq!(
        tab_ref("tmux:local-tab:herdr:side:3"),
        Some(TabRef::Named {
            session: "side".into(),
            id: 3
        })
    );
    // A terminal no saved tab holds is its own tab.
    assert_eq!(tab_ref(&format!("tmux:{LEFT}")), None);
    assert_eq!(tab_ref("tmux:tab:x"), None);
    assert_eq!(tab_ref("core:tab:7"), None);
}

#[test]
fn a_phone_reaches_a_saved_tmux_tab_and_is_told_to_open_sheprd_for_a_loose_one() {
    let hub = Hub::offline(Layout::default());
    let pane = format!("tmux:{LEFT}");
    assert_eq!(
        hub.keeper("tmux:tab:7", &pane).unwrap(),
        Some(Keeper::Saved {
            tab: TabRef::File(7),
            terminal: LEFT.into()
        })
    );
    assert!(matches!(hub.keeper(&pane, &pane), Err(Error::TmuxUnkept)));
    assert!(matches!(
        hub.keeper("tmux:tab:7", "tmux:not-a-terminal"),
        Err(Error::UnknownChat)
    ));
}

#[test]
fn a_split_starts_a_labelled_shell_in_the_panes_folder_and_saves_it_beside() {
    let dir = tempfile::tempdir().unwrap();
    let path = saved(dir.path(), json!(LEFT));
    let tmux = Fake::default();
    let created = arrange(&tmux, &place(&path), &id(LEFT), &Op::SplitRight).unwrap();
    assert_eq!(created.as_deref(), Some(NEW));
    let spawned = tmux.spawned.lock().unwrap();
    assert_eq!(spawned[0].cwd.as_deref(), Some(Path::new("/repo")));
    assert_eq!(spawned[0].labels[WORKSPACE_LABEL], "kept");
    let location = location(&path);
    assert_eq!(location["panes"]["first"], LEFT);
    assert_eq!(location["panes"]["second"], NEW);
    assert_eq!(location["active"], NEW);
    assert!(tmux.killed.lock().unwrap().is_empty());
}

#[test]
fn zoom_and_names_change_only_the_saved_tab() {
    let dir = tempfile::tempdir().unwrap();
    let path = saved(dir.path(), json!(LEFT));
    let tmux = Fake::default();
    let at = id(LEFT);
    arrange(&tmux, &place(&path), &at, &Op::Zoom).unwrap();
    arrange(
        &tmux,
        &place(&path),
        &at,
        &Op::RenameTab(Some("Servers".into())),
    )
    .unwrap();
    arrange(
        &tmux,
        &place(&path),
        &at,
        &Op::RenamePane(Some("api".into())),
    )
    .unwrap();
    let location = location(&path);
    assert_eq!(location["zoomed"], LEFT);
    assert_eq!(location["name"], "Servers");
    assert_eq!(location["names"][LEFT], "api");
    assert!(tmux.spawned.lock().unwrap().is_empty());
}

#[test]
fn a_tab_that_moved_on_is_refused_before_any_shell_starts() {
    let dir = tempfile::tempdir().unwrap();
    let path = saved(dir.path(), json!(NEW));
    let before = std::fs::read(&path).unwrap();
    let tmux = Fake::default();
    let refused = arrange(&tmux, &place(&path), &id(LEFT), &Op::SplitDown);
    assert!(refused.is_err());
    assert!(tmux.spawned.lock().unwrap().is_empty());
    assert_eq!(std::fs::read(&path).unwrap(), before);
}

#[test]
fn a_split_the_tab_cannot_take_ends_its_shell() {
    let dir = tempfile::tempdir().unwrap();
    // A full tab: every pane a split could add is taken.
    let leaves: Vec<String> = (0..sheprd_session::panes::MAX_PANES)
        .map(|n| format!("tmux-00000000-0000-4000-8000-{:012x}", n + 1))
        .collect();
    let panes = leaves.iter().skip(1).fold(
        json!(leaves[0]),
        |tree, leaf| json!({"axis": "row", "first": tree, "second": leaf}),
    );
    let path = saved(dir.path(), panes);
    let tmux = Fake::default();
    assert!(arrange(&tmux, &place(&path), &id(LEFT), &Op::SplitRight).is_err());
    assert_eq!(*tmux.killed.lock().unwrap(), vec![id(NEW)]);
}

#[test]
fn a_running_sheprd_keeps_the_change_for_itself() {
    let dir = tempfile::tempdir().unwrap();
    let path = saved(dir.path(), json!(LEFT));
    let lock = std::fs::File::create(sheprd_session::saved::lock_path(&path)).unwrap();
    lock.try_lock().unwrap();
    let tmux = Fake::default();
    let error = arrange(&tmux, &place(&path), &id(LEFT), &Op::Zoom).unwrap_err();
    // So the phone's daemon asks Sheprd instead.
    assert!(error.desktop_owns_layout());
    assert!(location(&path).get("zoomed").is_none());
}

#[test]
fn workspace_and_show_requests_are_not_a_tabs() {
    let dir = tempfile::tempdir().unwrap();
    let path = saved(dir.path(), json!(LEFT));
    let tmux = Fake::default();
    let error = arrange(&tmux, &place(&path), &id(LEFT), &Op::Show).unwrap_err();
    assert!(matches!(error, Error::TmuxAction));
}
