use super::*;
use sheprd_client::Error;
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

/// What a host says about `batch` when `blocked` folders never answer.
fn host(batch: &[String], blocked: impl Fn(&String) -> bool) -> Identities {
    let found: Vec<_> = batch
        .iter()
        .take_while(|cwd| !blocked(cwd))
        .map(|_| Found::Outside)
        .collect();
    let error = (found.len() < batch.len()).then_some(Error::ScriptTimeout);
    Identities {
        found,
        ready: true,
        error,
    }
}

fn silent(error: Option<Error>) -> Identities {
    Identities {
        found: Vec::new(),
        ready: false,
        error,
    }
}

#[test]
fn a_host_is_asked_about_all_its_folders_at_once() {
    let calls = Mutex::new(Vec::new());
    let (answers, answering) = ask(&folders(MAX_IDENTITIES + 1), |batch| {
        calls.lock().unwrap().push(batch.len());
        host(batch, |_| false)
    });
    assert!(answering);
    assert_eq!(outside(&answers), vec![true; MAX_IDENTITIES + 1]);
    // The first batch, then what is left.
    assert_eq!(*calls.lock().unwrap(), [MAX_IDENTITIES, 1]);
}

#[test]
fn a_blocked_folder_hides_no_other_and_is_asked_about_once() {
    let folders = folders(MAX_IDENTITIES);
    for blocked in ["/src/0", "/src/1", "/src/63"] {
        let calls = Mutex::new(Vec::new());
        let (answers, answering) = ask(&folders, |batch| {
            calls.lock().unwrap().extend_from_slice(&[batch.to_vec()]);
            host(batch, |cwd| cwd == blocked)
        });
        assert!(answering);
        let expected: Vec<_> = folders.iter().map(|cwd| cwd != blocked).collect();
        assert_eq!(outside(&answers), expected, "{blocked}");
        // Not one command for each folder after it.
        let calls = calls.into_inner().unwrap();
        assert!(calls.len() <= 1 + MAX_PROBE_WORKERS, "{}", calls.len());
        assert!(calls[1..].iter().flatten().all(|cwd| cwd != blocked));
    }
}

#[test]
fn a_host_that_cannot_be_reached_is_asked_once() {
    // A connection that says nothing times out as a blocked folder does.
    for error in [
        Some(Error::ScriptUnsupported),
        Some(Error::ScriptTimeout),
        None,
    ] {
        let calls = Mutex::new(0);
        let error = Mutex::new(Some(error));
        let count = 2 * MAX_IDENTITIES + 1;
        let (answers, answering) = ask(&folders(count), |_| {
            *calls.lock().unwrap() += 1;
            silent(error.lock().unwrap().take().unwrap())
        });
        assert!(!answering);
        assert_eq!(answers.len(), count);
        assert!(answers.iter().all(|a| matches!(a, Lookup::Unavailable)));
        assert_eq!(*calls.lock().unwrap(), 1);
    }
}

#[test]
fn a_host_lost_after_a_blocked_folder_is_not_asked_again() {
    let calls = Mutex::new(0);
    let (answers, answering) = ask(&folders(4 * MAX_IDENTITIES), |batch| {
        let mut calls = calls.lock().unwrap();
        *calls += 1;
        if *calls == 1 {
            host(batch, |_| true)
        } else {
            silent(Some(Error::ScriptTimeout))
        }
    });
    assert!(!answering);
    assert_eq!(answers.len(), 4 * MAX_IDENTITIES);
    // Those already being asked when the first one fails still finish.
    assert!(*calls.lock().unwrap() <= 1 + MAX_PROBE_WORKERS);
}

#[test]
fn answers_keep_their_folders_wherever_a_refresh_starts() {
    for first in 0..5 {
        let (answers, _) = ask_from(first, &folders(4), |batch| Identities {
            found: batch
                .iter()
                .map(|cwd| match cwd.as_str() {
                    "/src/1" => Found::Unavailable,
                    _ => Found::Outside,
                })
                .collect(),
            ready: true,
            error: None,
        });
        assert_eq!(outside(&answers), [true, false, true, true], "{first}");
    }
    assert!(ask_from(3, &[], |_| panic!("asked")).0.is_empty());
}

#[test]
fn folders_after_many_blocked_ones_get_their_turn() {
    const BLOCKED: usize = 40;
    let folders = folders(BLOCKED + 10);
    let blocked = |cwd: &String| folders[..BLOCKED].contains(cwd);
    let mut answered = vec![false; folders.len()];
    for first in (0..folders.len()).step_by(MAX_PROBE_WORKERS) {
        // The time allowed runs out after this many blocked folders.
        let left = Mutex::new(5);
        let (answers, _) = ask_from(first, &folders, |batch| {
            let mut left = left.lock().unwrap();
            if *left == 0 {
                return silent(Some(Error::ScriptTimeout));
            }
            let said = host(batch, blocked);
            *left -= usize::from(said.error.is_some());
            said
        });
        for (seen, now) in answered.iter_mut().zip(outside(&answers)) {
            *seen |= now;
        }
    }
    assert_eq!(answered[BLOCKED..], [true; 10]);
}
