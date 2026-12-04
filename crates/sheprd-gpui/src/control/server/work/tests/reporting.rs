use super::*;
use crate::control::protocol::work::{Progress, ProgressInfo, ProgressState, Reply};
use gpui::TestAppContext;

fn info(response: Response) -> ProgressInfo {
    match response {
        Response::Work {
            reply: Reply::Progress { progress },
        } => progress,
        response => panic!("{response:?}"),
    }
}

#[gpui::test]
fn the_callers_space_takes_progress_and_only_its_own(cx: &mut TestAppContext) {
    let (view, cx) = cx.add_window_view(|window, cx| {
        let mut view = fixture_window(window, cx);
        connected(&mut view);
        view
    });
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            let here = caller(Some("w4"));
            assert_eq!(info(progress::status(view, &here, cx)).progress, None);

            let reported = Progress {
                state: ProgressState::Running { percent: 15 },
                label: Some("  Running\n\u{202e}tests  ".into()),
            };
            let shown = info(progress::set(view, &here, Some(reported), cx));
            assert_eq!(
                shown.progress,
                Some(Progress {
                    state: ProgressState::Running { percent: 15 },
                    label: Some("Running tests".into()),
                }),
                "the label is cleaned before it is kept"
            );
            assert_eq!(
                info(progress::status(view, &caller(Some("w5")), cx)).progress,
                None
            );

            let blank = Progress {
                state: ProgressState::Busy,
                label: Some(" \n ".into()),
            };
            let shown = info(progress::set(view, &here, Some(blank), cx)).progress;
            assert_eq!(shown.and_then(|progress| progress.label), None);

            let over = Progress {
                state: ProgressState::Failed { percent: Some(101) },
                label: None,
            };
            let refused = progress::set(view, &here, Some(over), cx);
            assert_eq!(error_code(&refused), Some(ErrorCode::InvalidRequest));
            assert!(info(progress::status(view, &here, cx)).progress.is_some());

            assert_eq!(info(progress::set(view, &here, None, cx)).progress, None);

            let missing = progress::status(view, &caller(Some("gone")), cx);
            assert_eq!(error_code(&missing), Some(ErrorCode::WorkspaceNotFound));
        });
    });
}
