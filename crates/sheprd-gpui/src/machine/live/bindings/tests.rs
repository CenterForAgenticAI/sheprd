use super::*;

fn used(name: &str, at: Instant) -> PaneBinding {
    PaneBinding {
        name: name.into(),
        remote: None,
        claimed: false,
        updated_at: at,
    }
}

fn shown(pane: &PaneMachines) -> Option<&str> {
    pane.shown(|_| true).map(|machine| machine.name.as_str())
}

#[test]
fn a_command_driving_two_machines_keeps_showing_the_first() {
    let start = Instant::now();
    let mut pane = PaneMachines::default();
    for second in 0..60 {
        let name = if second % 2 == 0 { "one" } else { "two" };
        pane.note(used(name, start + Duration::from_secs(second)), |_| true);
        assert_eq!(shown(&pane), Some("one"));
    }
    assert_eq!(pane.iter().count(), 2);
}

#[test]
fn another_machine_takes_over_once_the_shown_one_is_left_alone() {
    let start = Instant::now();
    let mut pane = PaneMachines::default();
    pane.note(used("one", start), |_| true);
    pane.note(used("two", start + Duration::from_secs(5)), |_| true);
    assert_eq!(shown(&pane), Some("one"));
    pane.note(used("two", start + SHOWN_HOLD), |_| true);
    assert_eq!(shown(&pane), Some("two"));
}

#[test]
fn a_machine_that_stopped_gives_way_at_once() {
    let start = Instant::now();
    let mut pane = PaneMachines::default();
    pane.note(used("one", start), |_| true);
    let only_two = |machine: &PaneBinding| machine.name == "two";
    pane.note(used("two", start + Duration::from_secs(1)), only_two);
    assert_eq!(shown(&pane), Some("two"));
}

#[test]
fn a_picked_machine_stays_until_it_stops() {
    let start = Instant::now();
    let mut pane = PaneMachines::default();
    pane.note(used("one", start), |_| true);
    pane.note(used("two", start), |_| true);
    pane.pick("two", None);
    let later = start + SHOWN_HOLD * 3;
    pane.note(used("one", later), |_| true);
    assert_eq!(shown(&pane), Some("two"));
    pane.note(used("one", later), |machine| machine.name == "one");
    assert_eq!(shown(&pane), Some("one"));
}

#[test]
fn a_claim_lasts_through_later_uses_and_the_shown_one_is_never_evicted() {
    let start = Instant::now();
    let mut pane = PaneMachines::default();
    let mut claim = used("one", start);
    claim.claimed = true;
    pane.note(claim, |_| true);
    pane.note(used("one", start), |_| true);
    for index in 0..MAX_PER_PANE * 2 {
        pane.note(used(&format!("vm-{index}"), start), |_| true);
    }
    assert_eq!(pane.iter().count(), MAX_PER_PANE);
    assert_eq!(shown(&pane), Some("one"));
    assert!(pane.prune(start + BINDING_TTL * 2));
    assert_eq!(pane.iter().count(), 1);
}
