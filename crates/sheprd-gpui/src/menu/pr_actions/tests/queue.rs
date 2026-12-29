//! `sheprd pr merge` and `pr queue` open the Git popup's confirmations, which
//! name what lands; a stacked merge says it lands the layers below.
use crate::menu::pr_actions::tests::{draw, input, open};
use crate::{
    menu::{Page, PrChange},
    pull_request::{QueueEntry, QueueState, ready_stacked_fixture},
};
use gpui::{TestAppContext, VisualTestContext};
use sheprd_control_protocol::protocol::hosts::QueueOp;

fn ask(
    view: &gpui::Entity<crate::SheprdWindow>,
    cx: &mut VisualTestContext,
    change: PrChange,
) -> bool {
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.dismiss_menu(window, cx);
            view.ask_pr_change(change, window, cx)
        })
    })
}

#[gpui::test]
fn queueing_a_stack_opens_a_confirmation_naming_every_layer_that_lands(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, ready_stacked_fixture().unwrap());
    assert!(ask(&view, cx, PrChange::Queue(QueueOp::Add)));
    draw(cx);
    cx.update(|_, cx| assert_eq!(view.read(cx).menu.page, Some(Page::PrQueue)));
    assert!(cx.debug_bounds("pr-queue-body").is_some());
    assert!(cx.debug_bounds("pr-queue-confirm").is_some());
    let lands = cx.update(|_, cx| view.read(cx).git_open_pull_request().unwrap().lands());
    assert_eq!(lands, [1362, 1364]);
}

#[gpui::test]
fn a_stacked_merge_dialog_says_it_lands_the_layers_below(cx: &mut TestAppContext) {
    let mut pr = ready_stacked_fixture().unwrap();
    pr.merge_methods = vec![crate::pull_request::MergeMethod::Squash];
    let (view, cx) = open(cx, pr);
    assert!(ask(&view, cx, PrChange::Merge));
    draw(cx);
    cx.update(|_, cx| assert_eq!(view.read(cx).menu.page, Some(Page::PrMerge)));
    assert!(cx.debug_bounds("pr-merge-stack").is_some());
}

#[gpui::test]
fn a_stack_that_went_stale_after_confirmation_opened_cannot_land(cx: &mut TestAppContext) {
    for change in [PrChange::Merge, PrChange::Queue(QueueOp::Add)] {
        let mut pr = ready_stacked_fixture().unwrap();
        pr.merge_methods = vec![crate::pull_request::MergeMethod::Squash];
        let (view, cx) = open(cx, pr.clone());
        assert!(ask(&view, cx, change));
        cx.update(|_, cx| {
            view.update(cx, |view, cx| {
                // The layer read failed, but the head and open layers still match.
                pr.omit_stack_layers();
                let now = std::time::Instant::now();
                view.seed_pr(input(), pr, now);
                view.update_pr_actions(now);
                let refreshed = view.git_open_pull_request().unwrap();
                let (stack, _) = refreshed.stack().unwrap();
                assert!(stack.stale);
                drop(refreshed);
                assert_eq!(view.menu.merge_target.as_ref(), view.pr_actions.target());
                match change {
                    PrChange::Merge => view.submit_pr_merge(cx),
                    PrChange::Queue(_) => view.submit_pr_queue(cx),
                }
                assert!(view.pr_actions.running().is_none());
                assert_eq!(
                    view.menu.error,
                    Some(sheprd_github::pr_actions::Error::MergeChanged.to_string())
                );
            })
        });
    }
}

#[gpui::test]
fn a_command_never_replaces_an_open_menu(cx: &mut TestAppContext) {
    let mut pr = ready_stacked_fixture().unwrap();
    pr.queue = Some(QueueEntry {
        state: QueueState::Queued,
        position: 1,
        eta: None,
    });
    let (view, cx) = open(cx, pr);
    let opened = cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.ask_pr_change(PrChange::Queue(QueueOp::Remove), window, cx)
        })
    });
    assert!(!opened, "the Git popup the test opened stays");
    cx.update(|_, cx| assert_eq!(view.read(cx).menu.page, Some(Page::Git)));
}

#[gpui::test]
fn enter_confirms_a_command_opened_merge(cx: &mut TestAppContext) {
    let mut pr = ready_stacked_fixture().unwrap();
    pr.merge_methods = vec![crate::pull_request::MergeMethod::Squash];
    let (view, cx) = open(cx, pr);
    assert!(ask(&view, cx, PrChange::Merge));
    draw(cx);
    cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
    crate::sidebar::layout_tests::press_enter(cx);
    view.read_with(cx, |view, _| assert!(view.pr_actions.running().is_none()));
    cx.simulate_keystrokes("f6");
    cx.update(|window, cx| crate::sidebar::layout_tests::full_draw(window, cx).clear(cx));
    crate::sidebar::layout_tests::press_enter(cx);
    cx.update(|_, cx| {
        let view = view.read(cx);
        assert_eq!(view.menu.page, Some(Page::Git));
        assert!(view.pr_actions.running().is_some());
    });
}

#[gpui::test]
fn back_keeps_command_opened_git_actions_guarded(cx: &mut TestAppContext) {
    use crate::sidebar::layout_tests::{full_draw, press_enter};

    let (view, cx) = open(cx, crate::pull_request::fixture().unwrap());
    for change in [PrChange::Merge, PrChange::Queue(QueueOp::Add)] {
        assert!(ask(&view, cx, change));
        cx.update(|window, cx| full_draw(window, cx).clear(cx));
        cx.simulate_keystrokes("f6");
        let back = cx.debug_bounds("pr-dialog-back").unwrap();
        cx.simulate_click(back.center(), Default::default());
        cx.simulate_keystrokes("up");
        press_enter(cx);
        press_enter(cx);
        view.read_with(cx, |view, _| {
            assert_eq!(view.menu.git_selected, Some(crate::menu::git::Row::Merge));
            assert_eq!(view.menu.page, Some(Page::Git));
            assert!(view.pr_actions.running().is_none());
        });

        cx.simulate_keystrokes("f6");
        cx.update(|window, cx| full_draw(window, cx).clear(cx));
        press_enter(cx);
        cx.update(|window, cx| full_draw(window, cx).clear(cx));
        press_enter(cx);
        view.read_with(cx, |view, _| {
            assert_eq!(view.menu.page, Some(Page::PrMerge));
            assert!(view.pr_actions.running().is_none());
        });
    }
}
