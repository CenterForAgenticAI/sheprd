use super::*;
use sheprd_vm_menubar::updates::Hold;

fn offer() -> Offer {
    Offer {
        version: "20261229.12".into(),
        changes: Vec::new(),
    }
}

#[test]
fn nothing_shows_while_there_is_nothing_to_do() {
    for status in [
        Status::Bundled,
        Status::Off("why".into()),
        Status::Checking,
        Status::Unchecked("why".into()),
        Status::Current,
    ] {
        assert!(line(&status).is_none(), "{status:?}");
    }
}

#[test]
fn each_step_offers_what_can_be_done_about_it() {
    let press = |status: Status| {
        line(&status)
            .and_then(|line| line.press)
            .map(|(_, press)| press)
    };
    assert_eq!(press(Status::Available(offer())), Some(Press::Ask));
    assert_eq!(
        press(Status::Downloading {
            received: 1,
            total: 4
        }),
        Some(Press::Stop)
    );
    let waiting = |asked| Status::Waiting {
        hold: Hold::Agents,
        asked,
    };
    assert_eq!(press(waiting(false)), Some(Press::Ask));
    assert_eq!(press(waiting(true)), None);
    assert_eq!(press(Status::Installing), None);
    assert!(line(&Status::ReadOnly).is_some_and(|line| line.press.is_none()));
    assert_eq!(press(Status::Failed("why".into())), Some(Press::Retry));
    assert_eq!(press(Status::Updated), Some(Press::Dismiss));
}

#[test]
fn a_download_of_unknown_size_does_not_divide_by_zero() {
    let started = line(&Status::Downloading {
        received: 0,
        total: 0,
    });
    assert_eq!(started.and_then(|line| line.share), Some(0.));
    assert_eq!(progress(0, 0), "Starting");
}
