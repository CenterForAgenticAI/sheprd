use super::*;
use crate::teleport::tmux::tests::{CLAUDE, SHELL};
#[cfg(any(target_os = "linux", target_os = "macos"))]
use crate::teleport::tmux::tests::{fake_tmux, tmux_calls};

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn core_calls(home: &std::path::Path) -> Vec<String> {
    std::fs::read_to_string(home.join("calls"))
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect()
}

#[test]
fn a_terminal_belongs_to_the_backend_its_id_names() {
    assert_eq!(backend(SHELL), TerminalBackend::Tmux);
    assert_eq!(backend("t1"), TerminalBackend::Core);
    // Only the adapter's exact form is tmux's.
    assert_eq!(backend("tmux-1"), TerminalBackend::Core);
    let tab = Panes::single(TerminalId::new(CLAUDE).unwrap());
    assert_eq!(tab_backend(&tab), TerminalBackend::Tmux);
    let tab = Panes::single(TerminalId::new("t4").unwrap());
    assert_eq!(tab_backend(&tab), TerminalBackend::Core);
}

#[test]
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn each_terminal_is_read_and_ended_by_its_own_backend() {
    let (home, host) = core::tests::fake_core();
    fake_tmux(home.path());
    let cancelled = AtomicBool::new(false);
    let ids = ["t1".to_owned(), SHELL.to_owned()];
    let (found, _) = read(&host, &ids, &cancelled).unwrap();
    assert_eq!(found.len(), 2);
    assert_eq!(found[SHELL].cwd().as_deref(), Some("/w/app"));
    assert_eq!(core_calls(home.path()), ["get --json t1"]);
    assert!(
        tmux_calls(home.path())
            .iter()
            .all(|call| !call.contains("t1")),
        "tmux is never asked about a Herdr 2 terminal"
    );
    if cfg!(feature = "tmux") {
        stop(&host, &ids, &cancelled).unwrap();
        assert_eq!(core_calls(home.path())[1..], ["kill --json t1"]);
        assert!(
            tmux_calls(home.path())
                .iter()
                .any(|call| call.ends_with(&format!("kill-session -t ={SHELL}")))
        );
    }
}

#[test]
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn terminals_of_an_unfinished_move_end_and_kept_ones_stay() {
    let (home, host) = core::tests::fake_core();
    let mut spawned = Spawned::new(&host);
    spawned.push("t5".into());
    spawned.push("t6".into());
    drop(spawned);
    assert_eq!(
        core_calls(home.path()),
        ["kill --json t5", "kill --json t6"]
    );
    let mut spawned = Spawned::new(&host);
    spawned.push("t7".into());
    spawned.keep();
    assert_eq!(core_calls(home.path()).len(), 2);
}

#[test]
#[cfg(all(feature = "tmux", any(target_os = "linux", target_os = "macos")))]
fn tmux_terminals_of_an_unfinished_move_end_too() {
    let (home, host) = core::tests::fake_core();
    fake_tmux(home.path());
    let mut spawned = Spawned::new(&host);
    spawned.push(CLAUDE.into());
    drop(spawned);
    assert!(
        tmux_calls(home.path())
            .iter()
            .any(|call| call.ends_with(&format!("kill-session -t ={CLAUDE}")))
    );
    assert!(core_calls(home.path()).is_empty());
}

#[test]
#[cfg(all(feature = "tmux", any(target_os = "linux", target_os = "macos")))]
fn a_failing_core_still_ends_the_tmux_terminals() {
    let (home, host) = core::tests::fake_core();
    fake_tmux(home.path());
    // The core fails to end t8, yet the tmux terminal ends too.
    let ids = ["t8".to_owned(), CLAUDE.to_owned()];
    assert!(stop(&host, &ids, &AtomicBool::new(false)).is_err());
    assert!(
        tmux_calls(home.path())
            .iter()
            .any(|call| call.ends_with(&format!("kill-session -t ={CLAUDE}")))
    );
}
