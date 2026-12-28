//! The question asked once for each host.

use super::{scene::*, *};
use crate::{
    config::preferences::Preference,
    sidebar::layout_tests::full_draw,
    teleport::auto::consent::{ANSWER_WAIT, asked_host},
};
use core::prelude::v1::test;
use gpui::TestAppContext;
use mover::Ending;
use queue::{Queue, State};

/// A scene whose person has answered for no host.
fn unasked(cx: &mut TestAppContext) -> Scene<'_> {
    let mut scene = Scene::new(cx);
    scene.update(|view, _, _| view.config.teleport = TeleportConfig::default());
    scene
}

fn asking(queue: &Queue) -> bool {
    matches!(queue.moves.first().map(|queued| &queued.state), Some(State::Asking(question)) if question.host == "box")
}

fn click(scene: &mut Scene<'_>, id: &'static str) {
    scene
        .cx
        .update(|window, cx| full_draw(window, cx).clear(cx));
    let at = scene.cx.debug_bounds(id).unwrap().center();
    scene.cx.simulate_click(at, Default::default());
    scene.cx.run_until_parked();
}

fn saved(scene: &mut Scene<'_>) -> Vec<(String, bool)> {
    scene.cx.update(|_, cx| {
        let answers = cx.global::<Queue>().saved.iter();
        answers
            .map(|answer| match answer {
                Preference::TeleportAutoMoveHost { id, allowed, .. } => (id.clone(), *allowed),
                answer => panic!("{answer:?}"),
            })
            .collect()
    })
}

#[gpui::test]
fn a_move_waits_for_the_answer_and_the_next_one_does_not(cx: &mut TestAppContext) {
    let mut scene = unasked(cx);
    scene.queue();
    scene.until("asked", asking);
    scene.steps(30);
    assert_eq!((scene.recorded(), scene.hosts.runs().len()), (0, 0));
    let subject = scene.subject(0);
    let detail = scene.cx.update(|_, cx| {
        let (_, moving) = status(&subject.scope, "w4", cx).unwrap();
        // Test time runs ahead of the clock this is counted from.
        assert!(moving.expires_in_seconds.unwrap() < 2 * ANSWER_WAIT.as_secs());
        moving.detail.unwrap()
    });
    assert!(detail.contains("box"), "{detail}");

    click(&mut scene, "auto-teleport-allow");
    scene.until_ended();
    assert_eq!(scene.hosts.runs(), [BRANCH]);
    assert_eq!(saved(&mut scene), [("ssh:box".to_owned(), true)]);

    // Another worktree: nobody is asked again.
    scene.ask(1, when_idle()).unwrap();
    for _ in 0..60 {
        scene.step();
        assert!(!scene.cx.update(|_, cx| asking(cx.global::<Queue>())));
    }
    scene.until_ended();
    assert_eq!(scene.hosts.runs(), [BRANCH, OTHER]);
    assert_eq!(saved(&mut scene).len(), 1);
}

#[gpui::test]
fn a_refusal_lasts_and_the_next_best_host_is_asked_about(cx: &mut TestAppContext) {
    let mut scene = unasked(cx);
    scene.queue();
    scene.until("asked", asking);
    click(&mut scene, "auto-teleport-refuse");
    scene.until(
        "asked about farm",
        |queue| matches!(&queue.moves[0].state, State::Asking(question) if question.host == "farm"),
    );
    click(&mut scene, "auto-teleport-refuse");
    scene.until_ended();
    scene.stays(&said(Stay::NoAllowedHost));
    assert_eq!(
        saved(&mut scene),
        [
            ("ssh:box".to_owned(), false),
            ("ssh:farm".to_owned(), false)
        ]
    );
    scene.queue();
    scene.until_ended();
    assert_eq!(scene.stayed(), said(Stay::NoAllowedHost));
    assert_eq!((scene.recorded(), scene.hosts.runs().len()), (0, 0));
}

/// Nobody is at the desk: work goes on where it is, waits for the same
/// question once, and the late answer still counts.
#[gpui::test]
fn a_question_without_an_answer_holds_work_up_once(cx: &mut TestAppContext) {
    let mut scene = unasked(cx);
    scene.queue();
    scene.until("asked", asking);
    scene.now += ANSWER_WAIT;
    scene.step();
    scene.until_ended();
    let unanswered = said(Stay::NotAnswered {
        endpoint_id: "ssh:box".into(),
        host: "box".into(),
    });
    scene.stays(&unanswered);

    scene.ask(1, when_idle()).unwrap();
    for _ in 0..60 {
        scene.step();
        assert!(!scene.cx.update(|_, cx| asking(cx.global::<Queue>())));
    }
    scene.until_ended();
    assert_eq!(scene.stayed(), unanswered);

    // The question is still on the card, and leaves it with the answer.
    click(&mut scene, "auto-teleport-allow");
    assert!(
        scene
            .cx
            .update(|_, cx| cx.global::<Queue>().ended.is_empty())
    );
    assert_eq!(scene.hosts.runs(), [""; 0], "nothing moves by the answer");
    scene.queue();
    scene.until_ended();
    assert_eq!(scene.hosts.runs(), [BRANCH]);
}

/// Later results make room for each other, not for what is still asked.
#[gpui::test]
fn a_question_outlasts_later_results_until_it_is_answered(cx: &mut TestAppContext) {
    let mut scene = unasked(cx);
    let subject = scene.subject(0);
    let ask = |host: &str| Stay::NotAnswered {
        endpoint_id: format!("ssh:{host}"),
        host: host.into(),
    };
    let asked = |scene: &mut Scene<'_>| {
        scene.cx.update(|_, cx| {
            let ended = &cx.global::<Queue>().ended;
            let hosts = ended
                .iter()
                .filter_map(|ended| asked_host(&ended.ending).map(str::to_owned));
            (hosts.collect::<Vec<_>>(), ended.len())
        })
    };
    scene.cx.update(|_, cx| {
        let queue = cx.default_global::<Queue>();
        let asks = [ask("box"), ask("farm"), ask("box")];
        for stay in asks.into_iter().chain((0..20).map(|_| Stay::NoAllowedHost)) {
            queue.show(subject.clone(), Ending::Stayed(stay.into()));
        }
    });
    // Each host once, besides the last eight results.
    let both = vec!["ssh:farm".to_owned(), "ssh:box".to_owned()];
    assert_eq!(asked(&mut scene), (both, 10));

    scene.update(|view, window, cx| {
        view.answer_auto_moves("ssh:box".into(), true, window, cx);
    });
    assert_eq!(asked(&mut scene), (vec!["ssh:farm".to_owned()], 9));
}

/// A command waits seconds, not minutes; a dry run names the host and says
/// that the person decides.
#[gpui::test]
fn a_command_that_waits_is_answered_at_once(cx: &mut TestAppContext) {
    let mut scene = unasked(cx);
    scene.ask(0, Terms::default()).unwrap();
    for _ in 0..60 {
        scene.step();
        assert!(!scene.cx.update(|_, cx| asking(cx.global::<Queue>())));
    }
    scene.until_ended();
    assert!(scene.stayed().contains("box"), "{}", scene.stayed());

    let subject = scene.subject(0);
    let deciding = scene.update(|view, _, cx| Deciding::start(view, subject, Terms::default(), cx));
    let stay = Stay::NotAnswered {
        endpoint_id: "ssh:box".into(),
        host: "box".into(),
    };
    let decision = deciding.describe(Err(stay.into()), true);
    assert_eq!(decision.to.as_deref(), Some("box"));
    assert!(decision.reason.contains("allows"), "{}", decision.reason);
}

#[gpui::test]
fn the_person_can_drop_the_move_without_an_answer(cx: &mut TestAppContext) {
    let mut scene = unasked(cx);
    scene.queue();
    scene.until("asked", asking);
    click(&mut scene, "auto-teleport-cancel");
    scene.stays(&Reason::Cancelled.localize());
    assert!(saved(&mut scene).is_empty());
    scene.update(|view, _, _| assert!(!view.config.teleport.answered("ssh:box")));
}
