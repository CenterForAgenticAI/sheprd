use super::{
    target::{Place, What},
    *,
};
use crate::notification_mutes::Daemon;

mod followed;

fn alert(id: &str, state: State) -> Alert {
    Alert {
        target: Target {
            place: Place::Herdr1 {
                daemon: Daemon {
                    endpoint: "local".into(),
                    session: "s".into(),
                },
                boot: "boot".into(),
            },
            what: What::Agent(id.into()),
        },
        workspace: "w0".into(),
        title: id.into(),
        detail: "herdr".into(),
        state,
        seen: Cell::new(None),
    }
}

#[test]
fn an_alert_fires_once_its_target_worked_and_rested() {
    let start = Instant::now();
    let at = |ms| start + Duration::from_millis(ms);
    let mut one = alert("p0", State::Armed);
    // At rest from the start is no finish, however long it lasts.
    assert_eq!(one.note(Seen::Resting, at(0)), None);
    assert_eq!(one.note(Seen::Resting, at(60_000)), None);
    assert_eq!(one.note(Seen::Busy, at(61_000)), Some(Change::Started));
    one.state = State::Working;
    // The moment between two turns is none either.
    assert_eq!(one.note(Seen::Resting, at(62_000)), None);
    assert_eq!(one.note(Seen::Busy, at(63_000)), None);
    assert_eq!(one.note(Seen::Resting, at(64_000)), None);
    assert_eq!(one.note(Seen::Resting, at(65_000)), None);
    assert_eq!(one.note(Seen::Resting, at(65_999)), None);
    assert_eq!(one.note(Seen::Resting, at(66_000)), Some(Change::Finished));
    one.state = State::Finished;
    assert_eq!(one.note(Seen::Resting, at(90_000)), None);
    // A finished one outlives its target.
    assert_eq!(one.note(Seen::Gone, at(91_000)), None);
    assert_eq!(one.note(Seen::Gone, at(200_000)), None);
}

#[test]
fn a_closed_target_is_forgotten_only_once_it_stays_gone() {
    let start = Instant::now();
    let one = alert("p0", State::Working);
    assert_eq!(one.note(Seen::Gone, start), None);
    assert_eq!(one.note(Seen::Busy, start + SETTLE), None);
    let gone = start + SETTLE * 2;
    assert_eq!(one.note(Seen::Gone, gone), None);
    for second in 1..FORGET_AFTER.as_secs() {
        let now = gone + Duration::from_secs(second);
        assert_eq!(one.note(Seen::Gone, now), None);
    }
    assert_eq!(
        one.note(Seen::Gone, gone + FORGET_AFTER),
        Some(Change::Forgotten)
    );
}

#[test]
fn time_the_target_was_not_read_is_no_rest() {
    let start = Instant::now();
    let at = |ms| start + Duration::from_millis(ms);
    let one = alert("p0", State::Working);
    assert_eq!(one.note(Seen::Resting, at(0)), None);
    // The host did not answer for a while; it may have worked meanwhile.
    assert_eq!(one.note(Seen::Resting, at(30_000)), None);
    assert_eq!(one.note(Seen::Resting, at(31_000)), None);
    assert_eq!(one.note(Seen::Resting, at(32_000)), Some(Change::Finished));
}

#[test]
fn alerts_come_back_after_a_restart_and_a_damaged_file_starts_empty() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(FILE);
    let saved = Saved {
        alerts: vec![alert("p0", State::Finished), alert("p1", State::Working)],
    };
    state_file::replace(&path, &saved).unwrap();
    let mut loaded = FinishAlerts::at(Some(path.clone()));
    let states: Vec<_> = loaded.alerts.iter().map(|alert| alert.state).collect();
    assert_eq!(states, [State::Finished, State::Working]);
    loaded.writer.take().unwrap().finish();

    std::fs::write(&path, b"{").unwrap();
    let mut damaged = FinishAlerts::at(Some(path));
    assert!(damaged.alerts.is_empty());
    damaged.writer.take().unwrap().finish();
}

#[test]
fn saved_alerts_are_checked() {
    assert!(matches!(parse(b"x"), Err(Error::Json(_))));
    let mut bad = alert("p0", State::Armed);
    bad.title = "a\nb".into();
    let bytes = serde_json::to_vec(&Saved { alerts: vec![bad] }).unwrap();
    assert!(matches!(parse(&bytes), Err(Error::Invalid)));
}

#[gpui::test]
fn a_new_alert_never_drops_one_that_waits(cx: &mut gpui::TestAppContext) {
    let ids = |cx: &App| -> Vec<String> {
        FinishAlerts::all(cx)
            .iter()
            .map(|alert| alert.title.clone())
            .collect()
    };
    cx.update(|cx| {
        for id in 0..MAX_ALERTS {
            // Two of them finished, `p5` first.
            let state = match id {
                5 | 9 => State::Finished,
                _ => State::Armed,
            };
            let asked = FinishAlerts::arm(cx, alert(&format!("p{id}"), state));
            assert_eq!(asked, Asked::Waits);
        }
        for (id, dropped) in [("a", "p5"), ("b", "p9")] {
            assert!(ids(cx).contains(&dropped.to_owned()));
            assert_eq!(FinishAlerts::arm(cx, alert(id, State::Armed)), Asked::Waits);
            assert!(!ids(cx).contains(&dropped.to_owned()));
        }
        let before = ids(cx);
        assert_eq!(before.len(), MAX_ALERTS);
        assert_eq!(FinishAlerts::arm(cx, alert("c", State::Armed)), Asked::Full);
        assert_eq!(ids(cx), before);
        // One for the same target takes its place, so there is room for it.
        let again = alert("p1", State::Working);
        assert_eq!(FinishAlerts::arm(cx, again), Asked::Waits);
        assert_eq!(FinishAlerts::all(cx).len(), MAX_ALERTS);
        assert_eq!(
            FinishAlerts::arm(cx, alert("", State::Armed)),
            Asked::NotRunning
        );
    });
}

#[gpui::test]
fn a_removed_device_takes_its_alerts_along(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        let mut away = alert("p0", State::Working);
        let Place::Herdr1 { daemon, .. } = &mut away.target.place else {
            unreachable!()
        };
        daemon.endpoint = "ssh:box".into();
        FinishAlerts::arm(cx, away);
        FinishAlerts::arm(cx, alert("p0", State::Working));
        assert_eq!(FinishAlerts::all(cx).len(), 2, "one agent on each");
        FinishAlerts::forget_device(cx, "ssh:box");
        let left: Vec<_> = FinishAlerts::all(cx)
            .iter()
            .map(|alert| alert.target.place.endpoint())
            .collect();
        assert_eq!(left, ["local"]);
    });
}
