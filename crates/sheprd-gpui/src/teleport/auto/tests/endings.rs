//! What is said, or not, when a move ends otherwise than planned, and what
//! ends with whoever waited for it.

use super::{scene::*, *};
use core::prelude::v1::test;
use gpui::TestAppContext;
use mover::{Ending, Untold};
use queue::{Queue, State};
use std::{
    sync::{Arc, atomic::Ordering},
    time::Instant,
};

fn untold(scene: &mut Scene<'_>) -> Option<String> {
    scene.cx.update(
        |_, cx| match &cx.global::<Queue>().ended.last().unwrap().ending {
            Ending::Moved(moved) => moved.untold.as_ref().map(|untold| format!("{untold:?}")),
            Ending::Stayed(reason) => panic!("it stayed: {reason:?}"),
        },
    )
}

/// Two agents on one branch would work against each other, so not knowing is
/// no reason to go on.
#[gpui::test]
fn a_chat_goes_on_there_only_when_its_source_is_known_to_rest(cx: &mut TestAppContext) {
    let mut scene = Scene::new(cx);
    for (count, (run, expected)) in [
        (Run::SourceUnknown, Some(Untold::Unsure)),
        (Run::SourceEdited, Some(Untold::WentOnHere)),
        // Its programs were seen idle, and could not all be stopped.
        (Run::WarnsPrinted, None),
    ]
    .into_iter()
    .enumerate()
    {
        let path = scene._dir.path().join(format!("{count}.json"));
        scene
            .cx
            .update(|_, cx| cx.set_global(History::at(Some(path))));
        *scene.hosts.run.lock().unwrap() = run;
        scene.queue();
        scene.until_ended();
        scene.steps(20);
        let told = usize::from(expected.is_none());
        assert_eq!(scene.hosts.told().len(), told, "{expected:?}");
        assert_eq!(
            untold(&mut scene),
            expected.map(|untold| format!("{untold:?}"))
        );
    }
}

#[gpui::test]
fn a_host_that_hangs_keeps_no_read_nobody_waits_for(cx: &mut TestAppContext) {
    let mut scene = Scene::new(cx);
    scene.hosts.stalls.store(true, Ordering::SeqCst);
    let subject = scene.subject(0);
    let hosts = scene.hosts.clone();
    let settles = |count: usize| {
        (0..2000).any(|_| {
            std::thread::sleep(Duration::from_millis(1));
            hosts.stalled.load(Ordering::SeqCst) == count
        })
    };
    let asked: Vec<Deciding> = (0..3)
        .map(|_| {
            let subject = subject.clone();
            scene.update(|view, _, cx| Deciding::start(view, subject, Terms::default(), cx))
        })
        .collect();
    assert!(settles(3));
    drop(asked);
    assert!(
        settles(0),
        "each `--dry-run` ends its read when it gives up"
    );

    // The same for a queued move somebody cancels.
    let id = scene.queue();
    scene.until("checking", |queue| {
        matches!(queue.moves[0].state, State::Checking { .. })
    });
    assert!(settles(1));
    scene.update(|view, _, cx| view.cancel_auto_move(id, cx));
    assert!(settles(0));
}

#[gpui::test]
fn the_agent_that_cancels_its_running_move_is_not_told_to_go_on(cx: &mut TestAppContext) {
    let mut scene = Scene::new(cx);
    *scene.hosts.run.lock().unwrap() = Run::Hangs;
    let id = scene.queue();
    let hosts = scene.hosts.clone();
    scene.until("moving", |_| !hosts.runs().is_empty());
    let asker = scene.chats[0].clone();
    assert!(scene.update(|_, _, cx| cancel(id, Some(&asker), cx)));
    scene.until_ended();
    scene.steps(20);
    assert!(scene.stayed().contains("box"), "the person still reads it");
    assert!(scene.hosts.told().is_empty());
    // Nor after a restart.
    scene.quit();
    scene.restart(LEDGER);
    scene.steps(30);
    assert!(scene.hosts.told().is_empty());
}

/// `--yes` without `--when-idle`, whose command timed out or was stopped
/// while the move could not start.
#[gpui::test]
fn a_move_ends_with_the_command_that_waits_for_it(cx: &mut TestAppContext) {
    let mut scene = Scene::new(cx);
    let command = Arc::new(());
    let terms = || Terms {
        command: Some(Arc::downgrade(&command)),
        ..Terms::default()
    };
    // Recorded, and about to start.
    scene.ask(0, terms()).unwrap();
    scene.until("recorded", |queue| {
        matches!(queue.moves[0].state, State::Saving(_))
    });
    assert_eq!(scene.recorded(), 1);
    // And one that waits for the first to end.
    scene.ask(1, terms()).unwrap();
    drop(command);
    scene.until_ended();
    scene.steps(30);
    assert_eq!(scene.stayed(), Reason::Abandoned.localize());
    assert_eq!(scene.hosts.runs(), [""; 0]);
    assert_eq!(scene.recorded(), 0, "it never began, so it does not count");
    assert!(scene.hosts.told().is_empty(), "the command heard it");
}

/// A branch no limit can be kept by says nothing about the record, which the
/// person must not delete for it.
#[gpui::test]
fn a_worktree_without_a_name_is_not_blamed_on_the_record(cx: &mut TestAppContext) {
    let mut scene = Scene::new(cx);
    let mut subject = scene.subject(0);
    subject.branch = "x".repeat(4096);
    let mut deciding =
        scene.update(|view, _, cx| Deciding::start(view, subject, Terms::default(), cx));
    let later = Instant::now() + Duration::from_secs(60);
    let decided = (0..2000)
        .find_map(|_| {
            std::thread::sleep(Duration::from_millis(1));
            scene.sample();
            scene.update(|view, _, cx| deciding.poll(view, later, cx))
        })
        .unwrap();
    let reason = deciding.describe(decided, true).reason;
    assert_eq!(reason, said(Stay::Unnamed));
    assert!(!reason.contains("automatic-moves.json"), "{reason}");
}
