use super::*;
use sheprd_client::ConnectTarget;

const REMOTE_A: &str = "ssh:0123456789abcdef0123456789abcdef";
const REMOTE_B: &str = "ssh:fedcba9876543210fedcba9876543210";

fn remotes_window<'a>(
    cx: &'a mut TestAppContext,
    remotes: &[(&str, &str)],
) -> (Entity<SheprdWindow>, &'a mut VisualTestContext) {
    cx.add_window_view(|window, cx| {
        let mut view = fixture_window(window, cx);
        view.endpoints[0].connection.target = ConnectTarget::Local;
        for &(id, label) in remotes {
            view.endpoints.push(crate::endpoint::Endpoint::new(
                id.into(),
                label.into(),
                ConnectTarget::Ssh {
                    target: format!("dev@{label}"),
                    session: "default".into(),
                },
                true,
            ));
        }
        view
    })
}

#[gpui::test]
fn pause_all_rejects_when_no_remote_host_can_be_paused(cx: &mut TestAppContext) {
    let (view, cx) = remotes_window(cx, &[]);
    view.update(cx, |view, cx| {
        let response = pause::start_all(view, true, cx).unwrap_err();
        assert_eq!(error_code(&response), Some(ErrorCode::Unsupported));
    });
}

#[gpui::test]
fn pause_all_pauses_and_resumes_all_remote_hosts_leaving_local_alone(cx: &mut TestAppContext) {
    let (view, cx) = remotes_window(cx, &[(REMOTE_A, "remote-a"), (REMOTE_B, "remote-b")]);
    view.update(cx, |view, cx| {
        let pause::TagStarted::Waiting(mut watch) = pause::start_all(view, true, cx).unwrap()
        else {
            panic!("expected waiting writes");
        };
        let waiting: Vec<(String, _)> = watch
            .waiting()
            .into_iter()
            .map(|(id, ticket)| (id.to_owned(), ticket))
            .collect();
        let ids: Vec<&str> = waiting.iter().map(|(id, _)| id.as_str()).collect();
        assert_eq!(ids, [REMOTE_A, REMOTE_B]);
        assert!(!view.device_paused(crate::endpoint::LOCAL));
        assert!(view.device_paused(REMOTE_A));
        assert!(view.device_paused(REMOTE_B));

        let already = pause::start_all(view, true, cx).unwrap();
        assert!(matches!(
            already,
            pause::TagStarted::Already(Response::Done { .. })
        ));

        view.pause_written(REMOTE_A, Some(waiting[0].1), Ok(()), cx);
        assert_eq!(watch.poll(view), None);
        view.pause_written(REMOTE_B, Some(waiting[1].1), Ok(()), cx);
        let done = watch.poll(view).unwrap();
        assert!(matches!(
            done,
            Response::Done { ref message } if message.contains("Paused 2 remote hosts")
        ));

        let pause::TagStarted::Waiting(mut resuming) = pause::start_all(view, false, cx).unwrap()
        else {
            panic!("expected waiting resumes");
        };
        let resume_waiting: Vec<(String, _)> = resuming
            .waiting()
            .into_iter()
            .map(|(id, ticket)| (id.to_owned(), ticket))
            .collect();
        assert!(!view.device_paused(REMOTE_A));
        assert!(!view.device_paused(REMOTE_B));
        view.pause_written(REMOTE_A, Some(resume_waiting[0].1), Ok(()), cx);
        view.pause_written(REMOTE_B, Some(resume_waiting[1].1), Ok(()), cx);
        let resumed = resuming.poll(view).unwrap();
        assert!(matches!(
            resumed,
            Response::Done { ref message } if message.contains("Resumed 2 remote hosts")
        ));
    });
}
