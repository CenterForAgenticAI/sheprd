//! Back and Forward walk across Activity Bar screens and Workspaces.
use super::{
    sections::{local, show},
    *,
};
use crate::endpoint::Step;

fn panel(view: &gpui::Entity<SheprdWindow>, cx: &mut gpui::VisualTestContext) -> ActivityPanel {
    cx.update(|_, cx| view.read(cx).activity.panel)
}

#[gpui::test]
fn back_and_forward_walk_between_section_and_pane(cx: &mut gpui::TestAppContext) {
    let (view, cx) = local(cx);
    show(&view, cx, ActivityPanel::Issues);
    // The section's view opens an agent's pane, leaving for Workspaces.
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            let id = view.activity.section_view.unwrap();
            view.leave_activity_section(id, cx);
        })
    });
    assert_eq!(panel(&view, cx), ActivityPanel::Workspaces);
    assert!(cx.update(|_, cx| view.read(cx).can_travel(Step::Back, cx)));
    assert!(!cx.update(|_, cx| view.read(cx).can_travel(Step::Forward, cx)));
    cx.update(|window, cx| view.update(cx, |view, cx| view.travel(Step::Back, window, cx)));
    assert_eq!(panel(&view, cx), ActivityPanel::Issues);
    // Forward returns to Workspaces, and Back returns to the initial workspace stop.
    assert!(cx.update(|_, cx| view.read(cx).can_travel(Step::Forward, cx)));
    cx.update(|window, cx| view.update(cx, |view, cx| view.travel(Step::Forward, window, cx)));
    assert_eq!(panel(&view, cx), ActivityPanel::Workspaces);
}

#[gpui::test]
fn back_and_forward_walk_across_multiple_activity_panels(cx: &mut gpui::TestAppContext) {
    let (view, cx) = local(cx);
    show(&view, cx, ActivityPanel::PullRequests);
    show(&view, cx, ActivityPanel::Overview);
    show(&view, cx, ActivityPanel::Usage);

    assert_eq!(panel(&view, cx), ActivityPanel::Usage);
    assert!(cx.update(|_, cx| view.read(cx).can_travel(Step::Back, cx)));
    assert!(!cx.update(|_, cx| view.read(cx).can_travel(Step::Forward, cx)));

    cx.update(|window, cx| view.update(cx, |view, cx| view.travel(Step::Back, window, cx)));
    assert_eq!(panel(&view, cx), ActivityPanel::Overview);
    cx.update(|window, cx| view.update(cx, |view, cx| view.travel(Step::Back, window, cx)));
    assert_eq!(panel(&view, cx), ActivityPanel::PullRequests);
    cx.update(|window, cx| view.update(cx, |view, cx| view.travel(Step::Back, window, cx)));
    assert_eq!(panel(&view, cx), ActivityPanel::Workspaces);

    // Walking forward retraces every Activity Bar panel visited.
    cx.update(|window, cx| view.update(cx, |view, cx| view.travel(Step::Forward, window, cx)));
    assert_eq!(panel(&view, cx), ActivityPanel::PullRequests);
    cx.update(|window, cx| view.update(cx, |view, cx| view.travel(Step::Forward, window, cx)));
    assert_eq!(panel(&view, cx), ActivityPanel::Overview);
    cx.update(|window, cx| view.update(cx, |view, cx| view.travel(Step::Forward, window, cx)));
    assert_eq!(panel(&view, cx), ActivityPanel::Usage);
    assert!(!cx.update(|_, cx| view.read(cx).can_travel(Step::Forward, cx)));
}
