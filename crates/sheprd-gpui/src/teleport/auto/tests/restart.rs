//! What a chat hears after Sheprd quit, or crashed, during its move: how it
//! ended, once, and no move that goes on.

use super::{scene::*, *};
use core::prelude::v1::test;
use gpui::TestAppContext;
use mover::{Ending, Untold};
use queue::Queue;
use sheprd_chat_protocol::{EntryId, MoveNews, thread::transfer::Live};
use std::{path::Path, sync::atomic::Ordering};

fn live(idle: bool, last: u64) -> Option<Live> {
    Some(Live {
        agent: None,
        idle,
        last: Some(EntryId(last)),
        session: None,
        thread: None,
    })
}

fn quit(copy_on: Option<&str>) -> String {
    let copy_on = copy_on.map(str::to_owned);
    Reason::Quit { copy_on }.localize()
}

fn saved(path: &Path) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

/// How the only move listed ended.
fn ended(scene: &mut Scene<'_>) -> String {
    scene.cx.update(|_, cx| {
        let ended = &cx.global::<Queue>().ended;
        assert_eq!(ended.len(), 1);
        match &ended[0].ending {
            Ending::Moved(moved) => format!("{:?}", moved.untold),
            Ending::Stayed(reason) => panic!("it stayed: {reason:?}"),
        }
    })
}

#[gpui::test]
fn a_waiting_move_is_dropped_by_quitting_and_its_chat_told(cx: &mut TestAppContext) {
    let mut scene = Scene::new(cx);
    scene.agents(["working", "idle"]);
    scene.queue();
    scene.steps(3);
    scene.quit();
    scene.agents(["idle", "idle"]);
    scene.restart(LEDGER);
    scene.steps(30);
    scene.stays(&quit(None));
    assert_eq!(scene.hosts.runs(), [""; 0], "it is not taken up again");

    // The next start has nothing left to tell.
    scene.quit();
    scene.restart(LEDGER);
    scene.steps(30);
    assert!(scene.hosts.told().is_empty());
}

#[gpui::test]
fn a_move_cut_short_before_it_committed_stays(cx: &mut TestAppContext) {
    let mut scene = Scene::new(cx);
    *scene.hosts.run.lock().unwrap() = Run::Hangs;
    let id = scene.queue();
    let hosts = scene.hosts.clone();
    scene.until("moving", |_| !hosts.runs().is_empty());
    scene.quit();
    scene.restart(LEDGER);
    scene.steps(30);
    scene.stays(&quit(Some("box")));
    // For the stand-in's thread.
    drop((id, hosts));
}

/// The crash comes before the chat there is told, once the source stopped.
#[gpui::test]
fn a_committed_move_is_told_there_under_the_same_id(cx: &mut TestAppContext) {
    let mut scene = Scene::new(cx);
    scene.queue();
    scene.until_ended();
    let before = scene.until_told(1);
    let first = scene.restart(TOLD);
    // The source is not asked: it was stopped, so nothing answers there.
    scene.steps(30);
    let told = scene.until_told(1);
    assert_eq!(told, before, "the news it would have had");
    assert!(matches!(told[0].2, MoveNews::Moved { .. }));
    let ids = |hosts: &Fake| hosts.ids.lock().unwrap().clone();
    assert_eq!(ids(&scene.hosts), ids(&first), "so a chat takes it once");
    assert_eq!(ended(&mut scene), "None");
}

/// The crash comes between the commit and the end of the source's programs.
#[gpui::test]
fn after_a_crash_only_a_resting_source_lets_the_chat_there_go_on(cx: &mut TestAppContext) {
    let mut scene = Scene::new(cx);
    *scene.hosts.live.lock().unwrap() = live(true, 7);
    scene.queue();
    scene.until_ended();
    let crash = scene._dir.path().join(COMMITTED);
    let bytes = std::fs::read(&crash).unwrap();
    for (now, works, expected) in [
        (live(true, 7), false, None),
        (live(true, 9), false, Some(Untold::Unsure)),
        (live(false, 7), false, Some(Untold::WentOnHere)),
        // Another agent in the worktree.
        (live(true, 7), true, Some(Untold::WentOnHere)),
        // It never answers.
        (None, false, Some(Untold::Unsure)),
    ] {
        std::fs::write(&crash, &bytes).unwrap();
        scene.restart(COMMITTED);
        scene.agents([if works { "working" } else { "idle" }, "idle"]);
        *scene.hosts.live.lock().unwrap() = now.clone();
        scene.until("settled", |queue| {
            queue.ledger.left.is_empty() && !queue.ended.is_empty()
        });
        let told = scene.hosts.told();
        assert_eq!(told.len(), usize::from(expected.is_none()), "{now:?}");
        assert!(told.iter().all(|(place, ..)| place == "ssh:box"));
        assert_eq!(ended(&mut scene), format!("{expected:?}"), "{now:?}");
        scene.quit();
        assert_eq!(saved(&crash)["moves"], serde_json::json!([]));
    }
}

#[gpui::test]
fn a_host_that_is_away_is_tried_again_and_then_given_up(cx: &mut TestAppContext) {
    let mut scene = Scene::new(cx);
    scene.agents(["working", "idle"]);
    scene.queue();
    scene.quit();
    scene.restart(LEDGER);
    scene.hosts.unreachable.store(true, Ordering::SeqCst);
    scene.steps(300);
    let tries = scene.hosts.tries.load(Ordering::SeqCst);
    assert!((2..=4).contains(&tries), "{tries} tries in five minutes");
    scene.hosts.unreachable.store(false, Ordering::SeqCst);
    scene.steps(600);
    assert_eq!(scene.hosts.told().len(), 1);

    // A day later nobody waits for the news.
    let path = scene._dir.path().join("old.json");
    scene.restart("old.json");
    scene.queue();
    scene.quit();
    let mut old = saved(&path);
    old["moves"][0]["at"] = 1.into();
    std::fs::write(&path, old.to_string()).unwrap();
    scene.restart("old.json");
    scene.steps(30);
    assert!(scene.hosts.told().is_empty());
    scene.quit();
    assert_eq!(saved(&path)["moves"], serde_json::json!([]));
}

/// Nobody could be told after a restart, so the source goes on instead.
#[gpui::test]
fn a_move_whose_arrival_cannot_be_kept_does_not_commit(cx: &mut TestAppContext) {
    let mut scene = Scene::new(cx);
    scene.quit();
    scene.queue();
    scene.until_ended();
    assert!(scene.stayed().contains("box"), "{}", scene.stayed());
    let told = scene.until_told(1);
    assert!(matches!(&told[..], [(_, _, MoveNews::Stayed { .. })]));
}

#[test]
fn a_damaged_ledger_starts_a_new_one() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(LEDGER);
    std::fs::write(&path, "{").unwrap();
    let mut ledger = Ledger::at(Some(path));
    assert!(ledger.left.is_empty());
    ledger.finish();
}

/// It names worktrees and folders, so only the person reads it.
#[cfg(unix)]
#[gpui::test]
fn the_ledger_is_private(cx: &mut TestAppContext) {
    use std::os::unix::fs::PermissionsExt as _;
    let mut scene = Scene::new(cx);
    scene.queue();
    scene.quit();
    let file = std::fs::metadata(scene._dir.path().join(LEDGER)).unwrap();
    assert_eq!(file.permissions().mode() & 0o077, 0);
}
