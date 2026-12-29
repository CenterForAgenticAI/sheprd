use crate::{
    RailAction, RailComponent, RailTone,
    watch::{Listed, MAX_WATCHES, listed, outside_prompt, panel},
};

fn row(number: usize, outside: u64) -> Listed {
    Listed {
        url: format!("https://github.com/o/r/pull/{number}"),
        status: "3 checks passed".to_owned(),
        tone: RailTone::Success,
        outside,
    }
}

#[test]
fn what_outsiders_wrote_is_counted_with_a_button_the_person_confirms() {
    let rows = [row(1, 2), row(2, 0)];
    let panel = panel(&rows, &[], None).unwrap();
    panel.validate().unwrap();
    assert_eq!(listed(std::slice::from_ref(&panel)), rows);
    let buttons: Vec<_> = panel
        .body
        .iter()
        .filter_map(|part| match part {
            RailComponent::Actions { buttons } => Some(buttons),
            _ => None,
        })
        .flatten()
        .collect();
    assert_eq!(buttons.len(), 1);
    assert_eq!(buttons[0].label, "Send 2 outside comments on #1");
    // `Send` shows the whole prompt and goes only once confirmed.
    let prompt = outside_prompt(&rows[0].url);
    assert!(prompt.contains("--outside") && prompt.contains("untrusted"));
    assert_eq!(buttons[0].action, RailAction::Send { prompt });
}

#[test]
fn nothing_from_outside_adds_nothing_and_every_watch_fits() {
    assert_eq!(panel(&[row(1, 0)], &[], None).unwrap().body.len(), 1);
    let rows: Vec<_> = (1..=MAX_WATCHES).map(|number| row(number, 9)).collect();
    let panel = panel(&rows, &[], None).unwrap();
    panel.validate().unwrap();
    assert_eq!(listed(&[panel]), rows);
}
