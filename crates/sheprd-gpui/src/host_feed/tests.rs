#![allow(clippy::unwrap_used)]

use super::{Feed, Pool};
use std::{
    cell::RefCell,
    sync::{Arc, mpsc::TryRecvError},
    time::Instant,
};

fn value(answer: &super::Answer<u32>) -> u32 {
    *answer.as_ref().as_ref().unwrap()
}

#[test]
fn windows_reading_one_host_share_one_worker() {
    let pool = Pool::<&str, u32>::default();
    let started = RefCell::new(Vec::<Arc<Feed<u32>>>::new());
    let start = |feed| {
        started.borrow_mut().push(feed);
        true
    };
    let first = pool.read(&"build-01", 4, start).unwrap();
    let second = pool
        .read(&"build-01", 4, |_| panic!("a second worker was started"))
        .unwrap();
    assert_eq!(started.borrow().len(), 1);
    let feed = started.borrow()[0].clone();
    assert!(feed.publish(Ok(7)));
    assert_eq!(value(&first.try_recv().unwrap()), 7);
    assert_eq!(value(&second.try_recv().unwrap()), 7);

    // A window opened later sees the latest answer at once.
    let third = pool.read(&"build-01", 4, |_| unreachable!()).unwrap();
    assert_eq!(value(&third.try_recv().unwrap()), 7);
    assert!(matches!(third.try_recv(), Err(TryRecvError::Empty)));

    drop(first);
    drop(second);
    assert!(feed.wait(Instant::now()), "a reader is left");
    drop(third);
    assert!(
        !feed.wait(Instant::now()),
        "the last reader stops the worker"
    );
    assert!(!feed.publish(Ok(8)), "and its answers reach no one");
    assert_eq!(pool.running(), 0);
}

#[test]
fn a_host_read_again_after_its_worker_stopped_gets_a_new_one() {
    let pool = Pool::<&str, u32>::default();
    let mut starts = 0;
    drop(pool.read(&"build-01", 1, |_| true).unwrap());
    let reader = pool.read(&"build-01", 1, |feed| {
        starts += 1;
        feed.publish(Ok(1))
    });
    assert_eq!(starts, 1);
    assert_eq!(value(&reader.unwrap().try_recv().unwrap()), 1);
}

#[test]
fn a_worker_that_cannot_start_gives_no_reader() {
    let pool = Pool::<&str, u32>::default();
    assert!(pool.read(&"build-01", 1, |_| false).is_none());
    assert_eq!(pool.running(), 0);
}

#[test]
fn a_reader_behind_takes_the_next_answer() {
    let pool = Pool::<&str, u32>::default();
    let mut feed = None;
    let reader = pool
        .read(&"build-01", 1, |started| {
            feed = Some(started);
            true
        })
        .unwrap();
    let feed = feed.unwrap();
    assert!(feed.publish(Ok(1)));
    assert!(feed.publish(Ok(2)), "a full reader is kept");
    assert_eq!(value(&reader.try_recv().unwrap()), 1);
    assert!(feed.publish(Ok(3)));
    assert_eq!(value(&reader.try_recv().unwrap()), 3);
}
