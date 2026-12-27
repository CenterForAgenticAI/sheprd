use super::*;
use std::sync::Mutex;

fn folders(count: usize) -> Vec<String> {
    (0..count).map(|index| format!("/src/{index}")).collect()
}

fn outside(answers: &[Lookup]) -> Vec<bool> {
    answers
        .iter()
        .map(|answer| matches!(answer, Lookup::Ready(None)))
        .collect()
}

#[test]
fn a_host_is_asked_about_all_its_folders_at_once() {
    let calls = Mutex::new(Vec::new());
    let answers = ask(&folders(MAX_IDENTITIES + 1), |batch| {
        calls.lock().unwrap().push(batch.len());
        Identities {
            found: vec![Found::Outside; batch.len()],
            error: None,
        }
    });
    assert_eq!(outside(&answers), vec![true; MAX_IDENTITIES + 1]);
    assert_eq!(*calls.lock().unwrap(), [MAX_IDENTITIES, 1]);
}

#[test]
fn a_blocked_folder_does_not_hide_the_ones_after_it() {
    let answers = ask(&folders(4), |batch| {
        let found: Vec<_> = batch
            .iter()
            .take_while(|cwd| *cwd != "/src/1")
            .map(|_| Found::Outside)
            .collect();
        let error = (found.len() < batch.len()).then_some(sheprd_client::Error::ScriptTimeout);
        Identities { found, error }
    });
    assert_eq!(outside(&answers), [true, false, true, true]);
}

#[test]
fn a_host_that_cannot_be_reached_is_asked_once() {
    let calls = Mutex::new(0);
    let count = 2 * MAX_IDENTITIES + 1;
    let answers = ask(&folders(count), |_| {
        *calls.lock().unwrap() += 1;
        Identities {
            found: Vec::new(),
            error: Some(sheprd_client::Error::ScriptUnsupported),
        }
    });
    assert_eq!(answers.len(), count);
    assert!(answers.iter().all(|a| matches!(a, Lookup::Unavailable)));
    assert_eq!(*calls.lock().unwrap(), 1);
}

#[test]
fn a_host_lost_after_a_blocked_folder_is_not_asked_about_each_one() {
    let calls = Mutex::new(0);
    let answers = ask(&folders(MAX_IDENTITIES), |batch| {
        *calls.lock().unwrap() += 1;
        Identities {
            found: Vec::new(),
            error: Some(if batch.len() > 1 {
                sheprd_client::Error::ScriptTimeout
            } else {
                sheprd_client::Error::ScriptUnsupported
            }),
        }
    });
    assert_eq!(answers.len(), MAX_IDENTITIES);
    // Those already being asked when the first one fails still finish.
    assert!(*calls.lock().unwrap() <= 1 + super::super::MAX_PROBE_WORKERS);
}

#[test]
fn a_host_whose_answers_make_no_sense_is_asked_once() {
    let calls = Mutex::new(0);
    let answers = ask(&folders(MAX_IDENTITIES + 1), |_| {
        *calls.lock().unwrap() += 1;
        Identities {
            found: Vec::new(),
            error: None,
        }
    });
    assert_eq!(answers.len(), MAX_IDENTITIES + 1);
    assert_eq!(*calls.lock().unwrap(), 1);
}
