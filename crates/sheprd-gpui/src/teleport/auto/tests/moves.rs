//! Automatic moves from queue to end.

use super::{scene::*, *};
use crate::{sidebar::layout_tests::full_draw, teleport::unattended::Refusal};
use core::prelude::v1::test;
use gpui::{TestAppContext, WindowId};
use mover::{Ending, Untold};
use queue::{Check, Queue, State};
use sheprd_chat_protocol::MoveNews;
use std::{
    sync::{Arc, atomic::Ordering},
    time::Instant,
};

#[gpui::test]
fn a_queued_move_waits_for_every_agent_then_tells_the_chat_there(cx: &mut TestAppContext) {
    let mut scene = Scene::new(cx);
    scene.agents(["working", "idle"]);
    let focused = scene.cx.update(|window, cx| window.focused(cx));
    let id = scene.queue();
    scene.steps(60);
    assert_eq!(scene.hosts.checks.load(Ordering::SeqCst), 0);
    assert_eq!(scene.recorded(), 0);

    scene.agents(["idle", "idle"]);
    scene.until_ended();
    let told = scene.until_told(1);
    assert_eq!(scene.hosts.runs(), [BRANCH]);
    assert_eq!(scene.recorded(), 1);
    let expected = MoveNews::Moved {
        host: "box".into(),
        from: scene.update(|view, _, _| view.endpoints[0].label.clone()),
        left: vec!["db".into()],
        files: true,
    };
    let chat = chat_there(&scene.chats[0]);
    assert_eq!(told, [("ssh:box".to_owned(), chat, expected)]);

    // Nothing the person looks at changed.
    scene.update(|view, window, cx| {
        assert_eq!(view.selected_endpoint, 0);
        assert!(view.menu.page.is_none() && view.teleport.is_none());
        assert!(view.teleport_follow.is_none());
        assert!(window.focused(cx) == focused);
    });
    // The window that opened its tabs says where, and Show goes there.
    scene.update(|view, _, cx| {
        landed(id, "w9".into(), cx);
        view.show_auto_move(id, cx);
        assert!(view.teleport_follow.is_some());
        assert!(cx.global::<Queue>().ended.is_empty());
    });
}

#[gpui::test]
fn work_in_the_background_of_a_chat_keeps_the_move_waiting(cx: &mut TestAppContext) {
    let mut scene = Scene::new(cx);
    scene.hosts.background.store(true, Ordering::SeqCst);
    scene.queue();
    scene.steps(60);
    let checks = scene.hosts.checks.load(Ordering::SeqCst);
    assert!(
        (1..=5).contains(&checks),
        "asked {checks} times in a minute"
    );
    assert_eq!(scene.hosts.runs(), [""; 0]);
    scene.hosts.background.store(false, Ordering::SeqCst);
    scene.until_ended();
    assert_eq!(scene.hosts.runs(), [BRANCH]);
}

#[gpui::test]
fn a_move_that_waits_too_long_is_dropped(cx: &mut TestAppContext) {
    let mut scene = Scene::new(cx);
    scene.agents(["working", "idle"]);
    scene.queue();
    scene.steps(3);
    scene.now += queue::WAIT;
    scene.step();
    scene.stays(&Reason::Expired.localize());
    scene.agents(["idle", "idle"]);
    scene.steps(30);
    assert_eq!(scene.hosts.runs(), [""; 0], "it is not tried again");
}

#[gpui::test]
fn a_chat_that_left_is_not_waited_for(cx: &mut TestAppContext) {
    let mut scene = Scene::new(cx);
    scene.agents(["working", "idle"]);
    scene.queue();
    scene.steps(3);
    scene.update(|view, _, _| {
        Arc::make_mut(view.live.snapshot.as_mut().unwrap())
            .agents
            .clear();
    });
    scene.steps(30);
    assert!(
        scene
            .cx
            .update(|_, cx| !cx.global::<Queue>().moves.is_empty())
    );
    scene.until_ended();
    assert_eq!(scene.stayed(), Reason::ChatGone.localize());
    assert!(scene.hosts.told().is_empty(), "there is nobody to tell");
}

#[gpui::test]
fn the_person_cancels_a_waiting_move(cx: &mut TestAppContext) {
    let mut scene = Scene::new(cx);
    scene.agents(["working", "idle"]);
    let id = scene.queue();
    scene.step();
    scene.update(|view, _, cx| view.cancel_auto_move(id, cx));
    scene.agents(["idle", "idle"]);
    scene.steps(20);
    scene.stays(&Reason::Cancelled.localize());
    assert_eq!(scene.hosts.runs(), [""; 0]);
}

#[gpui::test]
fn the_agent_that_cancels_its_move_is_not_told_of_it(cx: &mut TestAppContext) {
    let mut scene = Scene::new(cx);
    let id = scene.queue();
    let asker = scene.chats[0].clone();
    assert!(scene.update(|_, _, cx| cancel(id, Some(&asker), cx)));
    assert!(!scene.update(|_, _, cx| cancel(id, Some(&asker), cx)));
    scene.steps(20);
    assert!(scene.hosts.told().is_empty());
}

/// Its command answers whoever ran it, not the chat that ended its turn.
#[gpui::test]
fn a_chat_whose_move_another_one_cancels_is_told(cx: &mut TestAppContext) {
    for other in [true, false] {
        for hangs in [true, false] {
            let mut scene = Scene::new(cx);
            let hosts = scene.hosts.clone();
            if hangs {
                *hosts.run.lock().unwrap() = Run::Hangs;
            }
            let id = scene.queue();
            if hangs {
                scene.until("moving", |_| !hosts.runs().is_empty());
            }
            // A shell of the worktree is no chat.
            let by = other.then(|| scene.chats[1].clone());
            assert!(scene.update(|_, _, cx| cancel(id, by.as_ref(), cx)));
            scene.until_ended();
            let told = scene.until_told(1);
            assert_eq!(told[0].1, scene.chats[0]);
            assert!(matches!(told[0].2, MoveNews::Stayed { .. }));
        }
    }
}

#[gpui::test]
fn cancelling_a_move_under_way_stops_it(cx: &mut TestAppContext) {
    let mut scene = Scene::new(cx);
    *scene.hosts.run.lock().unwrap() = Run::Hangs;
    let id = scene.queue();
    let hosts = scene.hosts.clone();
    scene.until("moving", |_| !hosts.runs().is_empty());
    scene.update(|view, _, cx| view.cancel_auto_move(id, cx));
    scene.until_ended();
    // A checkout may be left there, so the person reads more than that.
    assert!(scene.stayed().contains("box"), "{}", scene.stayed());
    assert_eq!(scene.until_told(1).len(), 1);
}

#[gpui::test]
fn the_settings_that_count_are_those_when_it_would_move(cx: &mut TestAppContext) {
    let mut scene = Scene::new(cx);
    scene.agents(["working", "idle"]);
    scene.queue();
    scene.steps(3);
    scene.update(|view, _, _| view.config.teleport.auto_moves = false);
    scene.agents(["idle", "idle"]);
    scene.until_ended();
    scene.stays(&said(Stay::Off));
    assert_eq!((scene.recorded(), scene.hosts.runs().len()), (0, 0));
}

#[gpui::test]
fn a_named_host_the_person_refuses_meanwhile_is_refused(cx: &mut TestAppContext) {
    let mut scene = Scene::new(cx);
    scene.agents(["working", "idle"]);
    let terms = Terms {
        host: Some(("ssh:farm".into(), "farm".into())),
        when_idle: true,
        command: None,
    };
    scene.ask(0, terms).unwrap();
    scene.steps(3);
    scene.update(|view, _, _| {
        view.config.teleport.answer("ssh:farm", false);
    });
    scene.until_ended();
    let host = "farm".into();
    scene.stays(&Reason::NotAllowed { host }.localize());
}

#[gpui::test]
fn a_named_host_is_the_only_one_considered(cx: &mut TestAppContext) {
    let mut scene = Scene::new(cx);
    let terms = Terms {
        host: Some(("ssh:farm".into(), "farm".into())),
        when_idle: true,
        command: None,
    };
    scene.ask(0, terms).unwrap();
    scene.until_ended();
    let told = scene.until_told(1);
    assert_eq!(told[0].0, "ssh:farm", "though box has more room");
}

#[gpui::test]
fn the_load_that_counts_is_read_when_it_would_move(cx: &mut TestAppContext) {
    let mut scene = Scene::new(cx);
    scene.agents(["working", "idle"]);
    scene.queue();
    scene.steps(3);
    scene.loads = vec![("local", 15.), ("box", 15.), ("farm", 15.)];
    scene.agents(["idle", "idle"]);
    scene.until_ended();
    scene.stays(&said(Stay::NoClearGain));
    assert_eq!((scene.recorded(), scene.hosts.runs().len()), (0, 0));
}

#[gpui::test]
fn two_worktrees_move_one_after_the_other(cx: &mut TestAppContext) {
    let mut scene = Scene::new(cx);
    scene.ask(0, when_idle()).unwrap();
    scene.ask(1, when_idle()).unwrap();
    assert_eq!(scene.ask(0, when_idle()), Err(Full::Already));
    scene.until_ended();
    let told = scene.until_told(2);
    let mut runs = scene.hosts.runs();
    runs.sort();
    assert_eq!(runs, [BRANCH, OTHER]);
    assert_eq!(scene.hosts.most_at_once.load(Ordering::SeqCst), 1);
    assert_eq!(scene.recorded(), 2);
    assert_eq!(told.len(), 2, "{told:?}");
    assert_ne!(told[0].1, told[1].1);
}

#[gpui::test]
fn nothing_starts_that_cannot_be_recorded(cx: &mut TestAppContext) {
    let mut scene = Scene::new(cx);
    // Decided as usual, and refused by the record alone.
    let id = format!("ssh:{}", "x".repeat(4096));
    scene.update(|view, _, _| {
        view.endpoints[1].id.clone_from(&id);
        view.config.teleport.auto_move_allowed_hosts = vec![id.clone()];
    });
    scene.queue();
    scene.until_ended();
    // The record is fine, so deleting it would help nobody.
    scene.stays(&said(Stay::Unnamed));
    assert_eq!(scene.hosts.runs(), [""; 0]);

    // And one whose history could never be opened.
    scene.cx.update(|_, cx| cx.set_global(History::at(None)));
    scene.queue();
    scene.until_ended();
    assert_eq!(scene.stayed(), said(Stay::HistoryUnavailable));
    assert_eq!(scene.hosts.runs(), [""; 0]);
}

/// The record is on disk before anything starts, so a restart keeps it.
#[gpui::test]
fn a_move_waits_for_its_record_to_be_saved(cx: &mut TestAppContext) {
    let mut scene = Scene::new(cx);
    let state = scene._dir.path().join("state");
    let path = state.join("moves.json");
    let kept = History::at(Some(path.clone()));
    scene.cx.update(|_, cx| cx.set_global(kept));
    // A file where the folder goes makes every save fail.
    std::fs::write(&state, "").unwrap();
    scene.queue();
    let saving = |queue: &Queue| queue.moving() && matches!(queue.moves[0].state, State::Saving(_));
    scene.until("recorded", saving);
    scene.steps(4);
    assert_eq!(scene.hosts.runs(), [""; 0]);
    assert_eq!(scene.recorded(), 1, "another decision counts it already");
    std::fs::remove_file(&state).unwrap();
    scene.until_ended();
    assert_eq!(scene.hosts.runs(), [BRANCH]);
    assert_eq!(History::at(Some(path)).moves().unwrap().len(), 1);
}

#[gpui::test]
fn a_move_cancelled_before_it_starts_does_not_count(cx: &mut TestAppContext) {
    let mut scene = Scene::new(cx);
    let id = scene.queue();
    scene.until("recorded", |queue| {
        matches!(queue.moves[0].state, State::Saving(_))
    });
    scene.update(|view, _, cx| view.cancel_auto_move(id, cx));
    scene.stays(&Reason::Cancelled.localize());
    assert_eq!((scene.recorded(), scene.hosts.runs().len()), (0, 0));
}

#[gpui::test]
fn a_move_whose_record_is_never_saved_is_given_up(cx: &mut TestAppContext) {
    let mut scene = Scene::new(cx);
    let state = scene._dir.path().join("state");
    let kept = History::at(Some(state.join("moves.json")));
    scene.cx.update(|_, cx| cx.set_global(kept));
    std::fs::write(&state, "").unwrap();
    scene.queue();
    scene.until_ended();
    scene.stays(&said(Stay::HistoryUnavailable));
    assert_eq!(scene.hosts.runs(), [""; 0]);
    assert_eq!(scene.recorded(), 0, "it never began, so it does not count");
}

/// The dialog lists a host saved twice once; the person may have allowed the
/// other entry.
#[gpui::test]
fn work_moves_to_the_allowed_entry_of_a_host_saved_twice(cx: &mut TestAppContext) {
    let mut scene = Scene::new(cx);
    let offered = scene.update(|view, _, _| {
        view.endpoints[2].connection.target = target("box");
        view.config.teleport.auto_move_allowed_hosts = vec!["ssh:farm".into()];
        let from = crate::teleport::host_for(&view.endpoints[0].connection.target).unwrap();
        view.teleport_destinations(0, &from).len()
    });
    assert_eq!(offered, 1);
    let subject = scene.subject(0);
    scene.update(|view, _, _| {
        let id = view.auto_move_offered(&subject, "ssh:farm".into());
        assert_eq!(id, "ssh:box", "what the dialog can open on");
    });
    scene.queue();
    scene.until_ended();
    let told = scene.until_told(1);
    assert_eq!(told[0].0, "ssh:farm");
}

#[gpui::test]
fn whatever_a_person_would_decide_refuses_the_move(cx: &mut TestAppContext) {
    let host = || "box".to_owned();
    let program = || "claude".to_owned();
    let refusals = [
        Refusal::AskerStays,
        Refusal::CommandAgain {
            program: program(),
            host: host(),
        },
        Refusal::GitHubToken { host: host() },
        Refusal::GitHubUnavailable { host: host() },
        Refusal::HistoryLost {
            program: program(),
            host: host(),
        },
        Refusal::NameMatch { host: host() },
        Refusal::ProgramMissing {
            program: program(),
            host: host(),
        },
        Refusal::Reclaim { host: host() },
        Refusal::SeveralRepositories { host: host() },
    ];
    let mut scene = Scene::new(cx);
    let mut reasons = std::collections::HashSet::new();
    for (count, refusal) in refusals.into_iter().enumerate() {
        // Each is another attempt, on another day.
        let path = scene._dir.path().join(format!("{count}.json"));
        scene
            .cx
            .update(|_, cx| cx.set_global(History::at(Some(path))));
        *scene.hosts.refusal.lock().unwrap() = Some(refusal.clone());
        scene.queue();
        scene.until_ended();
        assert!(
            reasons.insert(scene.stayed()),
            "{refusal:?} has no words of its own"
        );
        let told = scene.until_told(count + 1);
        assert_eq!(told.len(), count + 1, "{refusal:?}");
        assert_eq!(told[count].1, scene.chats[0]);
        assert!(matches!(told[count].2, MoveNews::Stayed { .. }));
    }
    assert_eq!(scene.hosts.runs(), [""; 0]);
}

#[gpui::test]
fn a_failed_move_is_told_once_and_not_tried_again(cx: &mut TestAppContext) {
    let mut scene = Scene::new(cx);
    *scene.hosts.run.lock().unwrap() = Run::Fails;
    scene.queue();
    scene.until_ended();
    // It may have left a checkout there, which the person can remove.
    assert!(scene.stayed().contains("box"), "{}", scene.stayed());
    scene.steps(60);
    let told = scene.until_told(1);
    assert_eq!(told.len(), 1);
    assert_eq!(told[0].0, "local");
    assert!(matches!(told[0].2, MoveNews::Stayed { .. }));
    assert_eq!(scene.hosts.runs(), [BRANCH]);
}

#[gpui::test]
fn a_chat_somebody_went_on_with_here_does_not_go_on_there(cx: &mut TestAppContext) {
    let mut scene = Scene::new(cx);
    *scene.hosts.run.lock().unwrap() = Run::SourceWentOn;
    scene.queue();
    scene.until_ended();
    scene.steps(20);
    assert!(scene.hosts.told().is_empty());
    scene.cx.update(|_, cx| {
        let queue = cx.global::<Queue>();
        assert!(matches!(
            &queue.ended[0].ending,
            Ending::Moved(moved) if matches!(moved.untold, Some(Untold::WentOnHere))
        ));
    });
}

#[gpui::test]
fn a_dry_run_decides_and_changes_nothing(cx: &mut TestAppContext) {
    let mut scene = Scene::new(cx);
    let subject = scene.subject(0);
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
    let decision = deciding.describe(decided, true);
    assert_eq!(decision.to.as_deref(), Some("box"));
    assert_eq!(scene.recorded(), 0);
    assert_eq!(scene.hosts.runs(), [""; 0]);
    assert!(scene.hosts.told().is_empty());
    scene.cx.update(|_, cx| {
        let queue = cx.global::<Queue>();
        assert!(queue.moves.is_empty() && queue.ended.is_empty());
    });
}

#[gpui::test]
fn without_waiting_a_working_chat_refuses_and_only_the_command_hears(cx: &mut TestAppContext) {
    let mut scene = Scene::new(cx);
    scene.agents(["working", "idle"]);
    scene.ask(0, Terms::default()).unwrap();
    scene.steps(20);
    assert_eq!(scene.stayed(), Reason::Working.localize());
    assert!(scene.hosts.told().is_empty());
}

/// The window that sampled the hosts closed before it decided.
#[gpui::test]
fn another_window_takes_over_a_decision(cx: &mut TestAppContext) {
    let mut scene = Scene::new(cx);
    scene.queue();
    scene.until("checking", |queue| {
        matches!(queue.moves[0].state, State::Checking { .. })
    });
    scene.cx.update(|_, cx| {
        let queued = &mut cx.global_mut::<Queue>().moves[0];
        let waiting = State::Waiting {
            idle: None,
            after: None,
        };
        let State::Checking { check, .. } = std::mem::replace(&mut queued.state, waiting) else {
            unreachable!("it was being checked");
        };
        let check: Check = check;
        queued.state = State::Checking {
            window: WindowId::from(u64::MAX),
            check,
        };
    });
    scene.until_ended();
    assert_eq!(scene.hosts.runs(), [BRANCH]);
    assert_eq!(scene.until_told(1).len(), 1);
}

#[gpui::test]
fn the_card_shows_a_move_from_the_queue_to_its_end(cx: &mut TestAppContext) {
    let mut scene = Scene::new(cx);
    let shown = |scene: &mut Scene<'_>| {
        scene
            .cx
            .update(|window, cx| full_draw(window, cx).clear(cx));
        scene.cx.debug_bounds("auto-teleport").is_some()
    };
    assert!(!shown(&mut scene));
    scene.agents(["working", "idle"]);
    let id = scene.queue();
    assert!(shown(&mut scene), "in the frame after it was asked for");
    let state = |scene: &mut Scene<'_>| {
        let subject = scene.subject(0);
        scene
            .cx
            .update(|_, cx| status(&subject.scope, "w4", cx).map(|(_, moving)| moving))
    };
    let queued = state(&mut scene).unwrap();
    assert_eq!(queued.worktree, BRANCH);
    assert!(
        queued
            .expires_in_seconds
            .is_some_and(|left| left <= 30 * 60)
    );
    scene.agents(["idle", "idle"]);
    scene.until_ended();
    assert!(shown(&mut scene), "it stays until the person dismisses it");
    let ended = state(&mut scene).unwrap();
    assert_eq!(ended.to.as_deref(), Some("box"));
    assert_eq!(ended.expires_in_seconds, None);
    scene.update(|view, window, cx| {
        view.dismiss_auto_move(id, cx);
        view.poll_auto_moves(window, cx);
    });
    assert!(!shown(&mut scene));
    assert!(state(&mut scene).is_none());
}

/// The person's card says what a host printed; an agent never reads it.
#[gpui::test]
fn what_a_host_printed_is_for_the_person_alone(cx: &mut TestAppContext) {
    let mut scene = Scene::new(cx);
    for (count, run) in [Run::Prints, Run::WarnsPrinted].into_iter().enumerate() {
        let path = scene._dir.path().join(format!("{count}.json"));
        scene
            .cx
            .update(|_, cx| cx.set_global(History::at(Some(path))));
        *scene.hosts.run.lock().unwrap() = run;
        scene.queue();
        scene.until_ended();
        let told = scene.until_told(count + 1);
        assert_eq!(told.len(), count + 1);
        let prompt = told[count].2.prompt();
        assert!(!prompt.contains(PRINTED), "{prompt}");

        let subject = scene.subject(0);
        scene.cx.update(|_, cx| {
            let (_, moving) = status(&subject.scope, "w4", cx).unwrap();
            let detail = moving.detail.unwrap();
            assert!(!detail.contains(PRINTED), "{detail}");
            let card = match &cx.global::<Queue>().ended.last().unwrap().ending {
                Ending::Stayed(reason) => reason.localize(),
                Ending::Moved(moved) => notice::moved_detail(moved, "here", Localize::localize),
            };
            assert!(card.contains(PRINTED), "{card}");
        });
    }
}
