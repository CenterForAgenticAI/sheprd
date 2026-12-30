use super::*;

mod followed;

fn alert(id: &str, state: State) -> Alert {
    Alert {
        target: Target {
            endpoint: "local".into(),
            what: What::Agent(id.into()),
        },
        boot: Some("boot".into()),
        pane: Some(id.into()),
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
fn the_oldest_alerts_go_first_and_a_target_has_one(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        for id in 0..=MAX_ALERTS {
            assert!(FinishAlerts::arm(
                cx,
                alert(&format!("p{id}"), State::Armed)
            ));
        }
        assert_eq!(FinishAlerts::all(cx).len(), MAX_ALERTS);
        assert!(!FinishAlerts::waits(cx, &alert("p0", State::Armed).target));
        assert!(FinishAlerts::arm(cx, alert("p1", State::Working)));
        assert_eq!(FinishAlerts::all(cx).len(), MAX_ALERTS);
        assert!(!FinishAlerts::arm(cx, alert("", State::Armed)));
    });
}
